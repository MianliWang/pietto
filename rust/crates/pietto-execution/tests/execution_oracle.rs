//! Differential test of `pietto.execution`'s pure layer against the oracle dump
//! (`tools/execution/dump_execution.py`): `failure` and `Failure.__str__` for every code, every
//! `_errors` classifier over a grid of exceptions, `record_failure`, `CompileRejected`, the PEP 562
//! table (`__getattr__`, `__dir__`) and `_access` (repr, pickle refusal, limit defaults).
// Sockets (Phase84's no-network guard, rust/clippy.toml): this runtime crate opens them.
#![allow(clippy::disallowed_types, clippy::disallowed_methods)]
// The oracle fixtures are Linux layouts with symbolic links.
#![cfg(unix)]
// The skeleton's template types (pietto-exec's `Arc<dyn EmissionArtifact>`) are not Send/Sync yet;
// the call helpers compare `Failure` by value.
#![allow(clippy::arc_with_non_send_sync, clippy::result_large_err)]

/// Python's `clean` fixture: a test reruns without the ambient `PG*` names.
#[path = "../../pietto-ast/tests/vectors/mod.rs"]
mod vectors;

#[path = "../../pietto-exec/tests/forge/clean.rs"]
mod clean;
#[path = "../../pietto-emit/tests/forge/recorded_orders.rs"]
mod recorded_orders;
#[path = "../../pietto-compiled/tests/common/recorded_reliances.rs"]
mod recorded_reliances;
#[path = "common/words.rs"]
mod words;

use pietto_compiled::ports::DescriptionCheckImpl;
use pietto_emit::_project::project_duckdb_emission::DuckDBExecutionFacts;
use pietto_exec::_project::project_execution_template::{
    ExecutionTemplate, prepare_compiled_template,
};
use pietto_exec::ports::ExecArtifactPortImpl;
use pietto_execution::execution::_access::{
    DuckDBArrowInput, ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess,
    PostgresDeploymentPremise, SQLiteFileInput,
};
use pietto_execution::execution::_errors as errors;
use pietto_execution::execution::_errors::{Failure, Raised};
use pietto_execution::execution::_query::{CompiledQuery, Template};
use pietto_execution::execution::_sqlite::SQLiteExecutionFacts;
use pietto_execution::execution::_workspace::WorkspaceRef;
use pietto_execution::execution::{_duckdb, _sqlite};
use pietto_execution::py::{Instance, Scalar, Value};
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_base::_project::project_compiled_schema::{Description, QueryBundle};
use pietto_project_base::_project::recorded_payload;
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::ports::{Date, Datetime, DecimalValue, PyValue};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use rusqlite::types::Value as SqlValue;
use std::sync::Arc;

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

fn pystr(value: &Json) -> PyStr {
    let Json::Str(s) = value else {
        panic!("str: {value:?}")
    };
    s.clone()
}

fn string(value: &Json) -> String {
    pystr(value).as_str().expect("no surrogates").to_owned()
}

fn opt(value: &Json) -> Option<String> {
    match value {
        Json::Null => None,
        value => Some(string(value)),
    }
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("array: {value:?}")
    };
    items
}

fn flag(value: &Json) -> bool {
    let Json::Bool(b) = value else { panic!("bool") };
    *b
}

/// `[code, detail, phase, sqlstate, cause]` of a classifier's result.
fn short(f: &Failure) -> Vec<Option<String>> {
    vec![
        Some(f.code.clone()),
        f.detail.clone(),
        f.phase.clone(),
        f.sqlstate.clone(),
        f.cause.clone(),
    ]
}

fn expected(value: &Json) -> Vec<Option<String>> {
    items(value).iter().map(opt).collect()
}

fn raised(value: &Json) -> Raised {
    Raised {
        module: string(get(value, "module")),
        name: string(get(value, "name")),
        args: match get(value, "args") {
            Json::Null => None,
            args => Some(items(args).iter().map(opt).collect()),
        },
        sqlstate: opt(get(value, "sqlstate")),
        sqlite_errorcode: match get(value, "errorcode") {
            Json::Null => None,
            Json::Int(n) => Some(n.decimal_unlimited().parse().unwrap()),
            other => panic!("errorcode {other:?}"),
        },
        text: string(get(value, "text")),
        import_error: flag(get(value, "import")),
        column: None,
    }
}

fn value(v: &Json) -> Value {
    let parts = items(v);
    match string(&parts[0]).as_str() {
        "none" => Value::None,
        "bool" => Value::Bool(flag(&parts[1])),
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
        "path" => Value::PathLike {
            type_name: string(&parts[1]),
            repr: string(&parts[2]),
            fspath: Box::new(value(&parts[3])),
        },
        "object" => Value::Object(instance(parts)),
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

fn int(value: &Json) -> i64 {
    let Json::Int(n) = value else {
        panic!("int: {value:?}")
    };
    n.decimal_unlimited().parse().unwrap()
}

/// The `PyValue` of an exact Decimal, date, datetime or UUID from its dumped fields.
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
            let (negative, rest) = text
                .strip_prefix('-')
                .map_or((false, text.as_str()), |rest| (true, rest));
            PyValue::Decimal(if rest == "Infinity" {
                DecimalValue::Infinite { negative }
            } else if let Some(payload) = rest.strip_prefix("sNaN") {
                DecimalValue::NaN {
                    negative,
                    signaling: true,
                    payload: payload.to_owned(),
                }
            } else if let Some(payload) = rest.strip_prefix("NaN") {
                DecimalValue::NaN {
                    negative,
                    signaling: false,
                    payload: payload.to_owned(),
                }
            } else {
                DecimalValue::Finite(pyvalue::decimal::PyDecimal::from_literal(&text).unwrap())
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
        "uuid" => PyValue::Uuid(string(&payload[1]).parse().unwrap()),
        kind => panic!("scalar kind {kind}"),
    }
}

/// `str` with the current working directory as its prefix written `<cwd>`.
fn under_cwd(path: PyStr) -> PyStr {
    let cwd = std::env::current_dir().unwrap();
    let cwd = pyvalue::codec::decode_utf8(
        std::os::unix::ffi::OsStrExt::as_bytes(cwd.as_os_str()),
        pyvalue::codec::Errors::SurrogateEscape,
    )
    .unwrap();
    let path: Vec<u32> = path.code_points().collect();
    let cwd: Vec<u32> = cwd.code_points().collect();
    if !path.starts_with(&cwd) {
        return PyStr::from_code_points(path).unwrap();
    }
    PyStr::from_code_points(
        "<cwd>"
            .chars()
            .map(u32::from)
            .chain(path[cwd.len()..].to_vec()),
    )
    .unwrap()
}

/// The real roots of the workspace scenario: a fresh 0700 directory (`<base>`) and the identities
/// the results showed so far (`<wsN>`).
struct Scratch {
    base: String,
    seen: Vec<String>,
    sinks: Vec<String>,
    /// `<ret:R>`: the retention a sink creation at root `.../R` returned.
    retentions: Vec<(String, String)>,
}

fn replaced(text: &[u32], from: &str, to: &str) -> Vec<u32> {
    let from: Vec<u32> = from.chars().map(u32::from).collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < text.len() {
        if text[k..].starts_with(&from) {
            out.extend(to.chars().map(u32::from));
            k += from.len();
        } else {
            out.push(text[k]);
            k += 1;
        }
    }
    out
}

impl Scratch {
    fn concrete_str(&self, text: &PyStr) -> PyStr {
        if let Some(name) = text
            .as_str()
            .and_then(|t| t.strip_prefix("<ret:")?.strip_suffix('>'))
            && let Some((_, retention)) = self.retentions.iter().rev().find(|(n, _)| n == name)
        {
            return PyStr::from(retention.as_str());
        }
        let mut cps: Vec<u32> = text.code_points().collect();
        for (k, identity) in self.seen.iter().enumerate() {
            cps = replaced(&cps, &format!("<ws{}>", k + 1), identity);
        }
        for (k, identity) in self.sinks.iter().enumerate() {
            cps = replaced(&cps, &format!("<snk{}>", k + 1), identity);
        }
        PyStr::from_code_points(replaced(&cps, "<base>", &self.base)).unwrap()
    }

    fn concrete(&self, v: &Value) -> Value {
        match v {
            Value::Str(text) => Value::Str(self.concrete_str(text)),
            Value::PathLike {
                type_name,
                repr,
                fspath,
            } => Value::PathLike {
                type_name: type_name.clone(),
                repr: repr.clone(),
                fspath: Box::new(self.concrete(fspath)),
            },
            Value::Object(Instance::WorkspaceRef(r)) => {
                let text = |s: &str| {
                    self.concrete_str(&PyStr::from(s))
                        .as_str()
                        .unwrap()
                        .to_owned()
                };
                Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
                    root: text(&r.root),
                    identity: text(&r.identity),
                })))
            }
            other => other.clone(),
        }
    }

    fn symbolic(&mut self, text: &str) -> String {
        let hex =
            |s: &str| s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        let mut text = text.to_owned();
        for (prefix, seen) in [("ws", &mut self.seen), ("snk", &mut self.sinks)] {
            let start = format!("{prefix}-");
            let width = start.len() + 32;
            for (at, _) in text.match_indices(&start) {
                let identity = text.get(at..at + width).unwrap_or_default();
                if identity.len() == width
                    && hex(&identity[start.len()..])
                    && !seen.iter().any(|s| s == identity)
                {
                    seen.push(identity.to_owned());
                }
            }
            for (k, identity) in seen.iter().enumerate() {
                text = text.replace(identity, &format!("<{prefix}{}>", k + 1));
            }
        }
        // A sink retention's retained-until time is the creation's wall clock.
        if let Some(at) = text.find("\"retained_until\":") {
            let from = at + "\"retained_until\":".len();
            let end = text[from..]
                .find(|c: char| !c.is_ascii_digit())
                .map_or(text.len(), |n| from + n);
            text.replace_range(from..end, "<until>");
        }
        text.replace(&self.base, "<base>")
    }
}

fn none_access() -> PostgresAccess {
    PostgresAccess {
        host: Value::None,
        port: Value::None,
        database: Value::None,
        user: Value::None,
        password: Value::None,
        sslmode: Value::None,
        ca_file: Value::None,
    }
}

fn mysql(host: Value) -> MySQLAccess {
    MySQLAccess {
        host,
        port: Value::None,
        database: Value::None,
        user: Value::None,
        password: Value::None,
        ca_file: Value::None,
        account: Value::None,
        roles: Value::None,
    }
}

thread_local! {
    static LIVE: Template = {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/postgres-project");
        let s = |text: &str| Value::Str(PyStr::from(text));
        pietto_execution::execution::_query::compile_query(
            &s(root),
            &s("main.pietto"),
            &s("table"),
            &s("active_items"),
            &s("postgres"),
            &s("contract.json"),
            &s("preserve"),
            // A live template needs the schema versions and a code identity of the right shape.
            &pietto_project_base::_project::project_compiled_schema::VERSIONS
                .iter()
                .map(|v| CompiledValue::Int(*v))
                .chain([CompiledValue::Str("0".repeat(64))])
                .collect::<Vec<_>>(),
        )
        .unwrap()
        ._template
        .clone()
    };
    /// A real SQLite template (the `sqlite/join/left` project of the exec baseline).
    static TEMPLATE: Template = joined(SQLITE_PROJECT);
}

const SQLITE_PROJECT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sqlite-project");

fn joined(root: &str) -> Template {
    let s = |text: &str| Value::Str(PyStr::from(text));
    pietto_execution::execution::_query::compile_query(
        &s(root),
        &s("main.pietto"),
        &s("query"),
        &s("joined"),
        &s("sqlite"),
        &s("contract.json"),
        &s("preserve"),
        &[],
    )
    .unwrap()
    ._template
    .clone()
}

fn joined_reading_all_orders(base: &std::path::Path) -> Template {
    let root = base.join("read-orders");
    std::fs::create_dir(&root).unwrap();
    let fixture = std::path::Path::new(SQLITE_PROJECT);
    for name in ["pietto.toml", "contract.json"] {
        std::fs::copy(fixture.join(name), root.join(name)).unwrap();
    }
    let mut query = std::fs::read_to_string(fixture.join("main.pietto")).unwrap();
    query.push_str(
        "        orders.amount\n        orders.note\n        orders.ok\n        orders.price\n",
    );
    std::fs::write(root.join("main.pietto"), query).unwrap();
    joined(root.to_str().unwrap())
}

/// A query of `dialect` over the SQLite template, or over the live one (the `postgres_rows`
/// `refuse-premise-none` project of the exec baseline) for `kind` "live", as the dump's
/// `query(dialect, template)` builds it.
fn query(dialect: &str, kind: &str) -> CompiledQuery {
    CompiledQuery {
        _template: if kind == "live" {
            LIVE.with(Template::clone)
        } else {
            TEMPLATE.with(Template::clone)
        },
        _origin: "live".to_owned(),
        _emission: None,
        _main_emits: None,
        _module: String::new().into(),
        _kind: String::new(),
        _name: String::new(),
        _dialect: dialect.to_owned(),
        _release: String::new(),
        _literal_policy: String::new(),
        _slots: vec![],
        _parameters: vec![],
        _package_root: false,
        _inputs: None,
        _bundled: Default::default(),
        _bundle: Default::default(),
    }
}

/// `["object", class, ...]`: an instance of one of the crate's classes, with the fields the
/// checks read.
fn instance(parts: &[Json]) -> Instance {
    match string(&parts[1]).as_str() {
        "CompiledQuery" => {
            Instance::CompiledQuery(Arc::new(query(&string(&parts[2]), &string(&parts[3]))))
        }
        "MySQLAccess" => Instance::MySQLAccess(Arc::new(mysql(value(&parts[2])))),
        "WorkspaceRef" => Instance::WorkspaceRef(Arc::new(WorkspaceRef {
            root: string(&parts[2]),
            identity: string(&parts[3]),
        })),
        "PostgresAccess" => Instance::PostgresAccess(Arc::new(none_access())),
        "PostgresDeploymentPremise" => {
            Instance::PostgresDeploymentPremise(Arc::new(PostgresDeploymentPremise {
                schemas: Value::None,
                verify: pietto_execution::py::Value::Str("trust".into()),
            }))
        }
        "MySQLDeploymentPremise" => {
            Instance::MySQLDeploymentPremise(Arc::new(MySQLDeploymentPremise {
                schemas: Value::None,
                verify: pietto_execution::py::Value::Str("trust".into()),
            }))
        }
        "DuckDBArrowInput" => Instance::DuckDBArrowInput(Arc::new(DuckDBArrowInput {
            name: Value::None,
            table: Value::None,
        })),
        "SQLiteFileInput" => {
            Instance::SQLiteFileInput(Arc::new(SQLiteFileInput { path: Value::None }))
        }
        "ExecutionLimits" => Instance::ExecutionLimits(Arc::new(ExecutionLimits::default())),
        class => panic!("class {class}"),
    }
}

/// One call's result: `Ok(Ok(value))` returned (`Some` for a helper's value), `Ok(Err(failure))`
/// refused, `Err(())` reached the private call (a `todo!()` until the lower crates land).
type Call = Result<Result<Option<Value>, Failure>, ()>;

fn call(name: &str, a: &[Value]) -> Call {
    use pietto_execution::execution::{
        _handle, _inspection, _publication, _query, _r2, _reference_sink, _relay, _retirement,
        _saved, _saved_read, _verified_export, _workspace,
    };
    fn out<T, E>(
        result: Result<T, E>,
        failure: impl Fn(E) -> Failure,
    ) -> Result<Option<Value>, Failure> {
        result.map(|_| None).map_err(failure)
    }
    let rejected = |e: errors::RequestRejected| *e.failure;
    // Past the request checks the dump's patched `_values` raised `Passed`; here the template's
    // compatibility refuses first (no `supported_compatibility()` is passed).
    fn checked<T, E>(
        result: Result<T, E>,
        failure: impl Fn(E) -> Failure,
    ) -> Result<Option<Value>, Failure> {
        match result.map(|_| None).map_err(failure) {
            Err(f) if f.detail.as_deref() == Some("code_identity_mismatch") => panic!("passed"),
            other => other,
        }
    }
    // Past the public checks the dump's patched open_workspace raised `Passed`; here the real
    // one refuses the relative root "root" (WORKSPACE_ROOT).
    fn reached<T>(
        result: Result<T, errors::RequestRejected>,
        failure: impl Fn(errors::RequestRejected) -> Failure,
    ) -> Result<Option<Value>, Failure> {
        match result.map(|_| None).map_err(failure) {
            // The public checks refuse with no cause; an owner's refusal names its class.
            Err(f) if f.cause.is_some() => panic!("passed"),
            other => other,
        }
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match name {
        // The dump's patched route prepare raised `Passed`: the real one's refusals pass too.
        "execute" => {
            match _handle::execute(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &Value::None,
                &[],
            ) {
                Err(e) if e.failure.cause.is_none() => Err(*e.failure),
                _ => panic!("passed"),
            }
        }
        "compile_query" => {
            match _query::compile_query(&a[0], &a[1], &a[2], &a[3], &a[4], &a[5], &a[6], &[]) {
                Err(_query::CompileQueryError::RequestRejected(e)) if e.failure.cause.is_none() => {
                    Err(*e.failure)
                }
                // Past the argument checks: the dump's patched private call raised `Passed`.
                _ => panic!("passed"),
            }
        }
        // Past the argument checks the dump's patched load and export raised `Passed`.
        "load_bundle" => match _query::load_bundle(&a[0], &a[1], &a[2], &a[3], &[]) {
            Err(e)
                if matches!(
                    e.failure.detail.as_deref(),
                    Some(
                        "payload_missing"
                            | "payload_type_mismatch"
                            | "trust_input_missing"
                            | "trust_input_type_mismatch"
                    )
                ) =>
            {
                Err(*e.failure)
            }
            _ => panic!("passed"),
        },
        "export_bundle" => match _query::export_bundle(&a[0]) {
            Ok(_) => panic!("passed"),
            Err(e) => Err(*e.failure),
        },
        "create_workspace" => out(_workspace::create_workspace(&a[0], &a[1]), rejected),
        "open_workspace" => out(_workspace::open_workspace(&a[0], &a[1]), rejected),
        "operation_result" => out(_workspace::operation_result(&a[0], &a[1]), rejected),
        "inspect_job" => out(_inspection::inspect_job(&a[0], &a[1]), rejected),
        "create_reference_sink" => out(
            _reference_sink::create_reference_sink(&a[0], &a[1], &a[2], &a[3], &a[4], &a[5]),
            rejected,
        ),
        "_sink_target" => out(
            _relay::_sink_target(&a[0], &a[1], &a[2], &a[3], &a[4], &a[5], &a[6]),
            rejected,
        ),
        "verified_export" => reached(
            _verified_export::verified_export(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &a[12],
                &a[13],
                &a[14],
                &[],
            ),
            rejected,
        ),
        "save" => checked(
            _saved::save(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &[],
            ),
            rejected,
        ),
        "save_recoverable" => checked(
            _r2::save_recoverable(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &[],
            ),
            rejected,
        ),
        "recover" => checked(
            _r2::recover(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &a[12],
                &a[13],
                &a[14],
                &a[15],
                &a[16],
                &a[17],
                &a[18],
                &[],
            ),
            rejected,
        ),
        "relay_live" => checked(
            _relay::relay_live(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &a[12],
                &a[13],
                &a[14],
                &a[15],
                &a[16],
                &[],
            ),
            rejected,
        ),
        "retire_generation" => out(
            _retirement::retire_generation(&a[0], &a[1], &a[2], &a[3], &[]),
            rejected,
        ),
        "publish_saved_generation" => reached(
            _publication::publish_saved_generation(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &a[12],
                &a[13],
                &a[14],
                &[],
            ),
            rejected,
        ),
        "open_saved_read" => reached(
            _saved_read::open_saved_read(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &a[12],
                &a[13],
                &a[14],
                &a[15],
                &a[16],
                &a[17],
                &[],
            ),
            rejected,
        ),
        "release_saved_read" => reached(
            _saved_read::release_saved_read(
                &a[0],
                &a[1],
                &a[2],
                &a[3],
                &a[4],
                &a[5],
                &a[6],
                &a[7],
                &a[8],
                &a[9],
                &a[10],
                &a[11],
                &a[12],
                &a[13],
                &a[14],
                &a[15],
                &a[16],
                &[],
            ),
            rejected,
        ),
        "_parameters" => _saved::_parameters(&a[0])
            .map(|got| Some(got.map_or(Value::None, Value::Dict)))
            .map_err(rejected),
        "_compatibility" => _saved_read::_compatibility(&a[0])
            .map(|(a, b, c, d, text)| {
                let int = |n: i64| Value::Int(pyvalue::PyInt::from(n));
                Some(Value::Tuple(vec![
                    int(a),
                    int(b),
                    int(c),
                    int(d),
                    Value::Str(text),
                ]))
            })
            .map_err(rejected),
        other => panic!("call {other}"),
    }))
    .map_err(|_| ())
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

/// Whether the oracle's answer is Python's error for an int that is too large.
fn overflowed(want: &[Option<String>]) -> bool {
    want.iter().flatten().any(|word| word == "OverflowError")
}

/// The job store's own refusal of an argument.
fn refused(code: &str, word: &str) -> Vec<Option<String>> {
    let cause = Some("JobStoreError");
    fields(&errors::failure(code, Some(word), None, None, cause))
}

/// The job store's profile refusal off the qualified build: 0.2.3's `storage_profile` refuses a
/// platform other than Linux before it reads the SQLite build.
const PROFILE_REFUSED: &str = if cfg!(target_os = "linux") {
    "workspace_engine_mismatch"
} else {
    "workspace_platform_mismatch"
};

/// Off the qualified build the job store refuses the profile and the SQLite route defence 9.
fn unqualified_store(fields: &[Option<String>]) -> bool {
    fields.iter().flatten().any(|f| f == PROFILE_REFUSED)
}

/// Off the qualified build no workspace, sink or retention is ever made: a step naming one an
/// earlier step made for the oracle (`<wsN>`, `<snkN>`, `<ret:...>` or its root) refuses for that.
fn unmade(args: &Json, made: &[String]) -> bool {
    let args = format!("{args:?}");
    (["<ws", "<snk", "<ret:"].iter()).any(|p| args.contains(p))
        || made.iter().any(|root| args.contains(root.as_str()))
}

/// A step's recorded result with the word `to` for the word `from`.
fn reworded(result: &Json, from: &str, to: &str) -> Json {
    Json::Array(
        (items(result).iter())
            .map(|item| match item {
                Json::Str(word) if word.as_str() == Some(from) => Json::Str(PyStr::from(to)),
                other => other.clone(),
            })
            .collect(),
    )
}

/// A public step off the qualified build: the store's profile refusal, or a step on an object an
/// earlier refused step would have made (`missing`).
fn unqualified_step(actual: &Json) -> bool {
    format!("{actual:?}").contains(PROFILE_REFUSED)
        || matches!(actual, Json::Array(a) if a.first().map(string).as_deref() == Some("missing"))
}

#[test]
fn execution_matches_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    // The private calls after the checks are todo!() for now: keep their panics off stderr.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !info.to_string().contains("not yet implemented") {
            report(info);
        }
    }));
    // The vectors are the porting host's answers: Linux x86-64 linking the SQLite build that
    // QUALIFIED_SQLITE names. Elsewhere (CI, macOS, Linux arm64, another C compiler) the job
    // workspace and the SQLite route refuse: those cells assert the refusal (or, past a workspace
    // that cannot exist, wait for the qualified run: the campaign's `--include-ignored` cell, whose
    // the_sqlite_build_is_qualified proves the build); every other kind compares on every build.
    let qualified_host = cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && pietto_jobs::_project::project_job_workspace::sqlite_build().is_ok_and(
            |(version, source, options)| {
                pietto_jobs::_project::project_job_workspace::QUALIFIED_SQLITE
                    .iter()
                    .any(|(v, s, o)| {
                        (*v, *s) == (version.as_str(), source.as_str())
                            && o.iter().copied().eq(options.iter().map(String::as_str))
                    })
            },
        );
    assert_eq!(_sqlite::qualified_build(), qualified_host);
    let unqualified_route = vec![
        Some("PIE-R2002".to_owned()),
        Some("DRIVER_PROFILE".to_owned()),
        Some("engine_build_mismatch".to_owned()),
        None,
        None,
        None,
    ];
    let data = crate::vectors::oracle_text("PIETTO_EXECUTION_VECTORS", "execution.vectors.zst");
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let parent = std::fs::canonicalize(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let base = parent.join(format!("execution-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&base)
        .unwrap();
    let mut scratch = Scratch {
        base: base.to_str().unwrap().to_owned(),
        seen: vec![],
        sinks: vec![],
        retentions: vec![],
    };
    let mut file_dir = String::new();
    let mut inspected: Option<Arc<pietto_jobs::_project::project_job_workspace::Workspace>> = None;
    let mut retired: Option<Value> = None;
    let mut repair: Vec<Json> = vec![];
    let mut valid_attempt = None;
    let all_orders = std::cell::OnceCell::new();
    // The roots the oracle's workspace and sink steps made.
    let mut made_roots: Vec<String> = vec![];
    for (n, text) in data.lines().enumerate() {
        // 0.2.3 had one label for a full workspace or sink and for a budget outside its bounds.
        let text = if text.contains("\"call\":\"create") {
            text.replace("\"WORKSPACE_BUDGET\"", "\"WORKSPACE_BUDGET_BOUND\"")
                .replace("\"SINK_BUDGET\"", "\"SINK_BUDGET_BOUND\"")
        } else {
            text.to_owned()
        };
        let line = pyvalue::json_read::loads(
            &PyStr::from(text.as_str()),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let line = words::public(line);
        let kind = string(get(&line, "kind"));
        let at = format!("line {} ({kind})", n + 1);
        if !qualified_host
            && matches!(
                kind.as_str(),
                "inspect_fixture"
                    | "inspect_repair"
                    | "inspect"
                    | "retire_fixture"
                    | "retire"
                    | "retire_observe"
            )
        {
            // Each needs a workspace laid on the qualified build.
            *counts.entry(format!("{kind} unqualified")).or_default() += 1;
            continue;
        }
        match kind.as_str() {
            "failure" => {
                let input: Vec<Option<String>> = expected(get(&line, "in"));
                let f = errors::failure(
                    input[0].as_deref().unwrap(),
                    input[1].as_deref(),
                    input[2].as_deref(),
                    input[3].as_deref(),
                    input[4].as_deref(),
                );
                let fields = vec![
                    Some(f.code.clone()),
                    Some(f.category.clone()),
                    f.detail.clone(),
                    f.phase.clone(),
                    f.sqlstate.clone(),
                    f.cause.clone(),
                ];
                assert_eq!(fields, expected(get(&line, "fields")), "{at}");
                let text = f.__str__().unwrap();
                // Q17: a bundle holds the inputs of a compile and names no producer.
                let recorded = |text: &Json| {
                    string(text).replace(
                        "the bundle bytes are malformed, fail verification, or name a producer or \
                         compatibility other than the accepted ones",
                        "the bundle bytes are not what export_bundle() writes, name other code \
                         than the accepted compatibility, hold other inputs than the accepted \
                         producer names, or hold inputs that do not compile; or a pin, producer or \
                         compatibility given to recover() is not the one of the query's bundle",
                    )
                    // The installed code is Pietto's alone.
                    .replace("Pietto or ANTLR runtime code", "Pietto code")
                    // V5-3: a new workspace is v8, which keeps the reason of a failed run. What the
                    // system refuses is no fault of the workspace.
                    .replace(
                        "unqualified or not v7",
                        "unqualified or not v7 or v8, or the system did not open, read or write a file \
                         of the workspace or of the reference sink, as without permission or with too \
                         many open files, or did not start a thread",
                    )
                    // A cancel by another session has the code of the limit.
                    .replace(
                        "at the 10 second statement limit",
                        "at the 10 second statement limit, or another session canceled it",
                    )
                    // What the process has loaded counts too.
                    .replace(
                        "or the driver or PyArrow cannot be loaded",
                        "or the driver or PyArrow cannot be loaded; or this process loaded another \
                         PyArrow or ADBC driver before the pinned one was installed: restart it",
                    )
                    .replace(
                        "or cannot be loaded, or the schema cannot be built",
                        "or cannot be loaded, or this process loaded another PyArrow before the \
                         pinned one was installed and must be restarted, or the schema cannot be built",
                    )
                };
                assert_eq!(text, recorded(get(&line, "str")), "{at}");
                let rejected = errors::ExecutionError::RequestRejected(std::sync::Arc::new(
                    errors::RequestRejected::new(f.clone()),
                ));
                let base = errors::ExecutionError::new(f, None, None);
                for (k, exc) in items(get(&line, "exc")).iter().enumerate() {
                    let error = if k == 1 { &rejected } else { &base };
                    assert_eq!(
                        error.__str__().as_deref(),
                        Some(recorded(exc).as_str()),
                        "{at}"
                    );
                }
            }
            "classify" => {
                let error = raised(get(&line, "error"));
                // No code raises this label now: `MYSQL_SOURCE_COLUMN_TYPE` is its case.
                if error.text == "MYSQL_SOURCE_TEMPORAL_UUID_QUALIFICATION" {
                    continue;
                }
                let at = format!("{at} {error:?}");
                assert_eq!(
                    errors::category_word(&error),
                    opt(get(&line, "word")),
                    "{at}"
                );
                assert_eq!(
                    errors::sqlstate(error.sqlstate.as_deref()),
                    opt(get(&line, "sqlstate")),
                    "{at}"
                );
                assert_eq!(
                    errors::native_word(&error),
                    opt(get(&line, "native")),
                    "{at}"
                );
                let request = items(get(&line, "request"));
                assert_eq!(
                    short(&errors::request_failure(&error, false)),
                    expected(&request[0]),
                    "{at}"
                );
                assert_eq!(
                    short(&errors::request_failure(&error, true)),
                    expected(&request[1]),
                    "{at}"
                );
                for (name, got) in [
                    ("workspace", errors::workspace_failure(&error)),
                    ("sink", errors::sink_failure(&error)),
                    ("bundle", errors::bundle_failure(&error)),
                    ("batch", errors::batch_failure(&error)),
                    ("schema", errors::schema_failure(&error)),
                ] {
                    let mut want = expected(get(&line, name));
                    // Q17 gave a bundle's refusals new words, so the recorded ones hold no code
                    // and no public word.
                    if name == "bundle"
                        && matches!(
                            want[1].as_deref(),
                            Some(
                                "internal_bundle_code_identity"
                                    | "internal_bundle_size"
                                    | "internal_bundle_not_admitted"
                                    | "internal_compiled_content_pin"
                            )
                        )
                    {
                        let compiled = error.name == "CompiledError";
                        let code = if compiled { "PIE-R1008" } else { "PIE-R1999" };
                        want[0] = Some(code.to_owned());
                    }
                    assert_eq!(short(&got), want, "{at} {name}");
                }
                for (k, want) in items(get(&line, "attempt")).iter().enumerate() {
                    let phase = if k % 2 == 0 { None } else { Some("read") };
                    let got = errors::attempt_failure(
                        &error,
                        phase,
                        k & 4 != 0,
                        k & 2 != 0,
                        k & 1 != 0,
                        false,
                    );
                    assert_eq!(short(&got), expected(want), "{at} attempt {k}");
                }
            }
            "record" => {
                let input = expected(get(&line, "in"));
                let got = errors::record_failure(
                    input[0].as_deref(),
                    input[1].as_deref(),
                    input[2].as_deref(),
                    input[3].as_deref().unwrap(),
                );
                let fields = vec![
                    Some(got.code.clone()),
                    Some(got.category.clone()),
                    got.detail.clone(),
                    got.phase.clone(),
                    got.sqlstate.clone(),
                    got.cause.clone(),
                ];
                assert_eq!(fields, expected(get(&line, "fields")), "{at}");
            }
            "compile_rejected" => {
                let input = expected(get(&line, "in"));
                let error = errors::CompileRejected::new(
                    input[0].as_deref().unwrap(),
                    b"{}",
                    input[1].as_deref().unwrap(),
                );
                assert_eq!(error.text, string(get(&line, "str")), "{at}");
                assert_eq!(error.status, input[0].clone().unwrap(), "{at}");
            }
            "dir" => {
                let globals: Vec<String> =
                    items(get(&line, "globals")).iter().map(string).collect();
                let want: Vec<String> = items(get(&line, "dir")).iter().map(string).collect();
                assert_eq!(pietto_execution::execution::__dir__(&globals), want, "{at}");
            }
            "getattr" => {
                let got = pietto_execution::execution::__getattr__(&pystr(get(&line, "name")));
                assert_eq!(got.err(), opt(get(&line, "error")), "{at}");
            }
            "owner" => {
                let got = pietto_execution::execution::__getattr__(&pystr(get(&line, "name")));
                assert_eq!(got.ok(), Some(string(get(&line, "owner")).as_str()), "{at}");
            }
            "repr" => {
                let v: Vec<Value> = items(get(&line, "values")).iter().map(value).collect();
                let got = match string(get(&line, "class")).as_str() {
                    "PostgresAccess" => {
                        let mut v = v.into_iter();
                        let mut next = || v.next().unwrap();
                        PostgresAccess {
                            host: next(),
                            port: next(),
                            database: next(),
                            user: next(),
                            password: next(),
                            sslmode: next(),
                            ca_file: next(),
                        }
                        .__repr__()
                    }
                    "MySQLAccess" => {
                        let mut v = v.into_iter();
                        let mut next = || v.next().unwrap();
                        MySQLAccess {
                            host: next(),
                            port: next(),
                            database: next(),
                            user: next(),
                            password: next(),
                            ca_file: next(),
                            account: next(),
                            roles: next(),
                        }
                        .__repr__()
                    }
                    "DuckDBArrowInput" => {
                        let mut v = v.into_iter();
                        DuckDBArrowInput {
                            name: v.next().unwrap(),
                            table: v.next().unwrap(),
                        }
                        .__repr__()
                    }
                    class => panic!("class {class}"),
                };
                assert_eq!(got.unwrap(), string(get(&line, "repr")), "{at}");
            }
            "reduce" => {
                let p = &Value::Int(pyvalue::PyInt::from(2));
                let got = match string(get(&line, "class")).as_str() {
                    "PostgresAccess" => PostgresAccess {
                        host: Value::None,
                        port: Value::None,
                        database: Value::None,
                        user: Value::None,
                        password: Value::None,
                        sslmode: Value::None,
                        ca_file: Value::None,
                    }
                    .__reduce_ex__(p),
                    "MySQLAccess" => MySQLAccess {
                        host: Value::None,
                        port: Value::None,
                        database: Value::None,
                        user: Value::None,
                        password: Value::None,
                        ca_file: Value::None,
                        account: Value::None,
                        roles: Value::None,
                    }
                    .__reduce_ex__(p),
                    "PostgresDeploymentPremise" => PostgresDeploymentPremise {
                        schemas: Value::None,
                        verify: pietto_execution::py::Value::Str("trust".into()),
                    }
                    .__reduce_ex__(p),
                    "MySQLDeploymentPremise" => MySQLDeploymentPremise {
                        schemas: Value::None,
                        verify: pietto_execution::py::Value::Str("trust".into()),
                    }
                    .__reduce_ex__(p),
                    "DuckDBArrowInput" => DuckDBArrowInput {
                        name: Value::None,
                        table: Value::None,
                    }
                    .__reduce_ex__(p),
                    "SQLiteFileInput" => SQLiteFileInput { path: Value::None }.__reduce_ex__(p),
                    "ResultHandle" => {
                        pietto_execution::execution::_handle::ResultHandle::__reduce_ex__(p)
                    }
                    "RelayCloseHandle" => {
                        pietto_execution::execution::_relay::RelayCloseHandle::__reduce_ex__(p)
                    }
                    "SaveCloseHandle" => {
                        pietto_execution::execution::_saved::SaveCloseHandle::__reduce_ex__(p)
                    }
                    "VerifiedExport" => {
                        pietto_execution::execution::_verified_export::VerifiedExport::__reduce_ex__(
                            p,
                        )
                    }
                    class => panic!("class {class}"),
                };
                assert_eq!(got.err(), Some(string(get(&line, "text"))), "{at}");
            }
            "limits" => {
                let limits = ExecutionLimits::default();
                // 0.2.3 had no second run.
                let recorded = string(get(&line, "repr"));
                assert_eq!(
                    limits.__repr__().unwrap().replace(", second_run=True", ""),
                    recorded,
                    "{at}"
                );
                let want: Vec<Value> = items(get(&line, "values"))
                    .iter()
                    .enumerate()
                    .map(|(k, v)| match v {
                        Json::Int(n) => Value::Int(n.clone()),
                        v if k == 4 => Value::Float(pyvalue::float::fromhex(&pystr(v)).unwrap()),
                        v => panic!("limit {v:?}"),
                    })
                    .collect();
                let got = vec![
                    limits.batch_rows,
                    limits.batch_bytes,
                    limits.max_rows,
                    limits.max_bytes,
                    limits.seconds,
                ];
                assert_eq!(got, want, "{at}");
            }
            "prelude" => {
                let call_name = string(get(&line, "call"));
                let args: Vec<Value> = items(get(&line, "args")).iter().map(value).collect();
                let got = call(&call_name, &args).map(|r| r.map_err(|f| fields(&f)));
                let want = match get(&line, "out") {
                    // Q17: the stand-in query passes the argument checks and has no inputs.
                    Json::Str(s)
                        if s.as_str() == Some("passed") && call_name == "export_bundle" =>
                    {
                        Ok(Err(fields(&errors::failure(
                            "PIE-R1004",
                            Some("internal_bundle_mismatch"),
                            None,
                            None,
                            Some("CompiledError"),
                        ))))
                    }
                    Json::Str(s) if s.as_str() == Some("passed") => Err(()),
                    want if string(&items(want)[0]) == "returned" => {
                        Ok(Ok(Some(value(&items(want)[1]))))
                    }
                    want => {
                        let mut want = expected(want);
                        // 0.2.3 gave a route that reads another dialect the word of an unknown one.
                        let routes = [
                            "postgres_rows",
                            "postgres_adbc",
                            "mysql_rows",
                            "duckdb_arrow",
                            "sqlite_file",
                        ];
                        let routes = &routes[..if call_name == "execute" { 5 } else { 3 }];
                        let known = |arg: &Value| match arg {
                            Value::Str(text) => {
                                text.as_str().is_some_and(|text| routes.contains(&text))
                            }
                            _ => false,
                        };
                        if want[2].as_deref() == Some("route_not_admitted")
                            && args.iter().any(known)
                        {
                            want[2] = Some("route_dialect_mismatch".to_owned());
                        }
                        // 0.2.3 raised the OverflowError of a wait past every float, which is now out
                        // of range as infinity is; these calls name no absolute root.
                        if overflowed(&want) {
                            want = refused("PIE-R1009", "internal_workspace_path");
                        }
                        Ok(Err(want))
                    }
                };
                assert_eq!(got, want, "{at} {call_name} {args:?}");
            }
            "end" => {
                let input = items(get(&line, "in"));
                let states: Vec<String> = items(&input[4]).iter().map(string).collect();
                let primary = errors::failure("PIE-R3003", None, None, None, None);
                let got = pietto_execution::execution::_handle::_end(
                    flag(&input[0]),
                    flag(&input[1]),
                    opt(&input[2]).as_deref(),
                    flag(&input[3]).then_some(&primary),
                    (&states[0], &states[1], &states[2], &states[3]),
                    flag(&input[5]),
                );
                assert_eq!(got, string(get(&line, "out")), "{at}");
            }
            "primary" => {
                let recorded = errors::failure("PIE-R3001", None, None, None, None);
                let got = match get(&line, "in") {
                    Json::Null => pietto_execution::execution::_handle::_primary(None, None, None),
                    input => {
                        let input = items(input);
                        let phase = opt(&input[0]);
                        pietto_execution::execution::_handle::_primary(
                            Some((phase.as_deref(), Some("57014"), Some("OSError"))),
                            None,
                            flag(&input[1]).then_some(&recorded),
                        )
                    }
                };
                match get(&line, "out") {
                    Json::Null => assert_eq!(got, None, "{at}"),
                    want => assert_eq!(got.as_ref().map(fields), Some(expected(want)), "{at}"),
                }
            }
            "warning" => {
                let outcome = Arc::new(pietto_execution::execution::_handle::Outcome {
                    attempt: string(get(&line, "attempt")),
                    route: String::new(),
                    end: String::new(),
                    source: String::new(),
                    transaction: String::new(),
                    delivery: String::new(),
                    cleanup: String::new(),
                    remote_source_use_end: String::new(),
                    rows: 0,
                    batches: 0,
                    bytes: 0,
                    deadline_expired: false,
                    cancel_requested: false,
                    cancel_sent: false,
                    cancel_observed: false,
                    primary: None,
                    cleanup_failures: vec![],
                    premise_compliance: String::new(),
                    native_definition_lifetime_exclusion: String::new(),
                    resources: None,
                    notes: Vec::new(),
                    row_security: Vec::new(),
                });
                let warning =
                    pietto_execution::execution::_handle::UnclosedHandleWarning::new(&outcome);
                assert_eq!(warning.text, string(get(&line, "str")), "{at}");
                assert_eq!(warning.code, string(get(&line, "code")), "{at}");
            }
            "bundle_repr" => {
                let bundle = pietto_execution::execution::_query::QueryBundle {
                    payload: b"abc".to_vec(),
                    pin: "a".repeat(64),
                    producer: "b'c".to_owned(),
                    compatibility: "c".to_owned(),
                };
                assert_eq!(bundle.__repr__(), string(get(&line, "repr")), "{at}");
            }
            "query_repr" => {
                let mut q = query("postgres", "live");
                q._module = "m".into();
                q._kind = "table".to_owned();
                q._name = "n'x".to_owned();
                q._release = "1".to_owned();
                q._literal_policy = "preserve".to_owned();
                assert_eq!(q.__repr__().unwrap(), string(get(&line, "repr")), "{at}");
            }
            "workspace_repr" => {
                let w = WorkspaceRef {
                    root: "r'".to_owned(),
                    identity: "ws-1".to_owned(),
                };
                assert_eq!(w.__repr__(), string(get(&line, "repr")), "{at}");
            }
            "bound" => {
                let declared = items(get(&line, "declared"));
                let uses: Vec<i64> = items(get(&line, "uses")).iter().map(int).collect();
                let values = value(get(&line, "values"));
                let parameters = match value(get(&line, "parameters")) {
                    Value::None => None,
                    Value::Dict(pairs) => Some(pairs),
                    other => panic!("parameters {other:?}"),
                };
                let got = match string(get(&line, "route")).as_str() {
                    "sqlite" => _sqlite::_bound(
                        &SQLiteExecutionFacts {
                            relations: 0,
                            recursive_relation: None,
                            counts: Vec::new(),
                            sources: vec![],
                            sql: String::new(),
                            result: vec![],
                            uses,
                            parameters: declared
                                .iter()
                                .map(|d| {
                                    let d = items(d);
                                    (string(&d[0]), string(&d[1]), flag(&d[2]))
                                })
                                .collect(),
                            joined: false,
                        },
                        &values,
                        parameters.as_deref(),
                    ),
                    "duckdb" => _duckdb::_bound(
                        &DuckDBExecutionFacts {
                            counts: Vec::new(),
                            sources: vec![],
                            sql: String::new(),
                            result: vec![],
                            elements: Default::default(),
                            list_sizes: Vec::new(),
                            parameters: declared
                                .iter()
                                .map(|d| {
                                    let d = items(d);
                                    let decimal = match &d[3] {
                                        Json::Null => None,
                                        pair => Some((int(&items(pair)[0]), int(&items(pair)[1]))),
                                    };
                                    (string(&d[0]), string(&d[1]), flag(&d[2]), decimal)
                                })
                                .collect(),
                            placeholders: uses,
                            threads: 1,
                        },
                        &values,
                        parameters.as_deref(),
                    ),
                    route => panic!("route {route}"),
                };
                let got = got
                    .map(|arguments| arguments.iter().map(|a| format!("{a:?}")).collect())
                    .map_err(|e| vec![e.module, e.name, e.text]);
                let out = items(get(&line, "out"));
                let want: Result<Vec<String>, Vec<String>> = match string(&out[0]).as_str() {
                    "returned" => Ok(items(&out[1])
                        .iter()
                        .map(|v| format!("{:?}", value(v).py_value()))
                        .collect()),
                    _ => Err(out[1..].iter().map(string).collect()),
                };
                assert_eq!(got, want, "{at}");
            }
            "workspace" => {
                use pietto_execution::execution::_workspace;
                let symbolic: Vec<Value> = items(get(&line, "args")).iter().map(value).collect();
                let a: Vec<Value> = symbolic.iter().map(|v| scratch.concrete(v)).collect();
                let got = match string(get(&line, "call")).as_str() {
                    "create_workspace" => _workspace::create_workspace(&a[0], &a[1]).map(Some),
                    "open_workspace" => _workspace::open_workspace(&a[0], &a[1]).map(Some),
                    "operation_result" => _workspace::operation_result(&a[0], &a[1]).map(|got| {
                        assert!(got.is_none(), "{at}: no operation was recorded");
                        None
                    }),
                    call => panic!("call {call}"),
                };
                let got = match got {
                    Ok(None) => vec![Some("none".to_owned())],
                    Ok(Some(r)) => vec![
                        Some("ref".to_owned()),
                        Some(scratch.symbolic(&r.root)),
                        Some(scratch.symbolic(&r.identity)),
                    ],
                    Err(e) => fields(&e.failure),
                };
                let want = expected(get(&line, "out"));
                if want[0].as_deref() == Some("ref") {
                    made_roots.extend(want[1].clone());
                }
                if qualified_host {
                    assert_eq!(got, want, "{at}");
                } else {
                    // A refusal before the profile check is the oracle's; no workspace opens.
                    let opened = matches!(got[0].as_deref(), Some("ref" | "none"));
                    assert!(
                        !opened
                            && (unqualified_store(&got)
                                || got == want
                                || unmade(get(&line, "args"), &made_roots)),
                        "{at}: {got:?}"
                    );
                }
            }
            "sink" => {
                use pietto_execution::execution::{_reference_sink, _relay};
                let symbolic: Vec<Value> = items(get(&line, "args")).iter().map(value).collect();
                let text = |v: &Value| v.text().unwrap_or_default().to_owned();
                let root = match &symbolic[0] {
                    Value::PathLike { fspath, .. } => text(fspath),
                    v => text(v),
                };
                let a: Vec<Value> = symbolic.iter().map(|v| scratch.concrete(v)).collect();
                let hex = |f: f64| pyvalue::float::hex(f);
                let got = match string(get(&line, "call")).as_str() {
                    "create" => _reference_sink::create_reference_sink(
                        &a[0], &a[1], &a[2], &a[3], &a[4], &a[5],
                    )
                    .map(|d| {
                        let name = root.rsplit('/').next().unwrap_or_default();
                        scratch
                            .retentions
                            .push((name.to_owned(), d.retention.clone()));
                        vec![
                            "descriptor".to_owned(),
                            scratch.symbolic(&d.root),
                            scratch.symbolic(&d.identity),
                            d.namespace.clone(),
                            d.epoch.to_string(),
                            scratch.symbolic(&d.retention),
                            d.budget_bytes.to_string(),
                            hex(d.busy_seconds),
                        ]
                    })
                    .map_err(|e| *e.failure),
                    "target" => {
                        _relay::_sink_target(&a[0], &a[1], &a[2], &a[3], &a[4], &a[5], &a[6])
                            .map(|t| {
                                vec![
                                    "target".to_owned(),
                                    scratch.symbolic(&t.root),
                                    scratch.symbolic(&t.identity),
                                    t.namespace.clone(),
                                    t.epoch.to_string(),
                                    scratch.symbolic(&t.retention),
                                    hex(t.busy_seconds),
                                    format!("{}", t.budget_bytes.unwrap()),
                                ]
                            })
                            .map_err(|e| *e.failure)
                    }
                    call => panic!("call {call}"),
                };
                let got = match got {
                    Ok(row) => row.into_iter().map(Some).collect(),
                    Err(f) => fields(&f),
                };
                let mut want = expected(get(&line, "out"));
                // 0.2.3 had the OverflowError also of an epoch past SQLite's INTEGER.
                if overflowed(&want) {
                    let word = match a.last() {
                        Some(Value::Int(_)) => "busy_seconds_out_of_range",
                        _ => "sink_contract_mismatch",
                    };
                    want = refused("PIE-R1002", word);
                }
                if matches!(want[0].as_deref(), Some("descriptor" | "target")) {
                    made_roots.extend(want[1].clone());
                }
                if qualified_host || got == want {
                    assert_eq!(got, want, "{at}");
                } else {
                    let made = matches!(got[0].as_deref(), Some("descriptor" | "target"));
                    assert!(
                        !made
                            && (unqualified_store(&got) || unmade(get(&line, "args"), &made_roots)),
                        "{at}: {got:?}"
                    );
                }
            }
            "file_tree" => {
                file_dir = format!("{}/files", scratch.base);
                std::fs::create_dir(&file_dir).unwrap();
                for op in items(get(&line, "ops")) {
                    let op = items(op);
                    let path = format!("{file_dir}/{}", string(&op[1]));
                    match string(&op[0]).as_str() {
                        // The recording reads a database of one byte, which SQLite takes for an
                        // empty one and the route refuses. Its case is about the -wal link.
                        "file" => std::fs::File::create(&path)
                            .unwrap()
                            .set_len(match int(&op[2]) {
                                1 => 2,
                                size => size.try_into().unwrap(),
                            })
                            .unwrap(),
                        "dir" => std::fs::create_dir(&path).unwrap(),
                        "symlink" => std::os::unix::fs::symlink(
                            string(&op[2]).replace("<dir>", &file_dir),
                            &path,
                        )
                        .unwrap(),
                        "fifo" => assert!(
                            std::process::Command::new("mkfifo")
                                .arg(&path)
                                .status()
                                .unwrap()
                                .success()
                        ),
                        "hardlink" => {
                            std::fs::hard_link(format!("{file_dir}/{}", string(&op[2])), &path)
                                .unwrap()
                        }
                        op => panic!("op {op}"),
                    }
                }
            }
            "file" => {
                let Value::Str(name) = value(get(&line, "name")) else {
                    panic!("{at}")
                };
                let mut path = PyStr::from(format!("{file_dir}/").as_str());
                path.push_pystr(&name);
                let got = match _sqlite::_file(&path) {
                    Ok(path) => vec![
                        "path".to_owned(),
                        path.to_str().unwrap().replace(&file_dir, "<dir>"),
                    ],
                    Err(error) => vec!["refused".to_owned(), error.0],
                };
                let want: Vec<String> = items(get(&line, "out")).iter().map(string).collect();
                assert_eq!(got, want, "{at}");
            }
            "qualified_build" => {
                // The Rust build's own bundled SQLite is the qualified one (owner 2026-12-02).
                assert_eq!(
                    _sqlite::qualified_build(),
                    flag(get(&line, "out")) && qualified_host,
                    "{at}"
                );
            }
            "inspect_fixture" => {
                let (opened, _publisher) = lay_fixture(&scratch.base, "inspect", &line);
                repair = items(get(&line, "repair")).to_vec();
                inspected = Some(opened);
            }
            "retire_fixture" => {
                let (opened, publisher) = lay_fixture(&scratch.base, "retire", &line);
                pietto_jobs::_project::project_job_workspace::write(&opened, |c| {
                    for row in items(get(&line, "repair")) {
                        let row = items(row);
                        let params: Vec<SqlValue> = items(&row[1])
                            .iter()
                            .map(|v| SqlValue::Text(string(v)))
                            .collect();
                        c.execute(&string(&row[0]), rusqlite::params_from_iter(params))?;
                    }
                    Ok(())
                })
                .unwrap();
                publisher.close().unwrap();
                retired = Some(Value::Object(Instance::WorkspaceRef(Arc::new(
                    WorkspaceRef {
                        root: opened.root.clone(),
                        identity: opened.identity.clone(),
                    },
                ))));
                opened.close().unwrap();
            }
            "retire" => {
                use pietto_execution::execution::_retirement;
                let text = |key: &str| Value::Str(pystr(get(&line, key)));
                let other = [CompiledValue::Str("x".to_owned())];
                let supported: &[CompiledValue] = if flag(get(&line, "compatible")) {
                    &[]
                } else {
                    &other
                };
                let got = match _retirement::retire_generation(
                    retired.as_ref().unwrap(),
                    &text("job"),
                    &text("generation"),
                    &text("operation"),
                    supported,
                ) {
                    Ok(r) => {
                        let result = Json::Array(
                            (r.result.iter())
                                .map(|(k, v)| Json::Array(vec![Json::Str(k.clone()), v.clone()]))
                                .collect(),
                        );
                        let result = pyvalue::json::dumps(&result, &Default::default()).unwrap();
                        format!(
                            "{:?}",
                            (
                                "reply",
                                &r.operation,
                                &r.kind,
                                &r.job,
                                r.sequence,
                                result.as_str().unwrap(),
                                &r.observation
                            )
                        )
                    }
                    Err(e) => format!("{:?}", ("refused", fields(&e.failure))),
                };
                let out = items(get(&line, "out"));
                let want = if string(&out[0]) == "reply" {
                    format!(
                        "{:?}",
                        (
                            "reply",
                            string(&out[1]),
                            string(&out[2]),
                            string(&out[3]),
                            int(&out[4]),
                            string(&out[5]),
                            string(&out[6])
                        )
                    )
                } else {
                    format!(
                        "{:?}",
                        ("refused", expected(&Json::Array(out[1..].to_vec())))
                    )
                };
                assert_eq!(got, want, "{at}");
            }
            "retire_observe" => {
                use pietto_execution::execution::_inspection;
                let Some(Value::Object(Instance::WorkspaceRef(r))) = &retired else {
                    panic!("retire_fixture first")
                };
                let opened = pietto_jobs::_project::project_job_workspace::open_workspace(
                    &r.root,
                    &r.identity,
                    pietto_jobs::_project::project_job_workspace::Number::Float(5.0),
                )
                .unwrap();
                let o =
                    _inspection::_observe(&opened, "job-00000000000000000000000000000001").unwrap();
                opened.close().unwrap();
                let got = format!(
                    "{:?}",
                    (
                        &o.job,
                        o.revision,
                        (o.generations.iter())
                            .map(|g| (&g.identity, &g.checkpoint, g.frontier, &g.closings))
                            .collect::<Vec<_>>()
                    )
                );
                let out = items(get(&line, "out"));
                let want = format!(
                    "{:?}",
                    (
                        string(&out[0]),
                        int(&out[1]),
                        (items(&out[2]).iter())
                            .map(|g| {
                                let g = items(g);
                                (
                                    string(&g[0]),
                                    opt(&g[1]),
                                    int(&g[2]),
                                    items(&g[3]).iter().map(string).collect::<Vec<_>>(),
                                )
                            })
                            .collect::<Vec<_>>()
                    )
                );
                assert_eq!(got, want, "{at}");
            }
            "inspect_repair" => {
                let opened = inspected.as_ref().unwrap();
                pietto_jobs::_project::project_job_workspace::write(opened, |c| {
                    for row in &repair {
                        let row = items(row);
                        let params: Vec<SqlValue> = items(&row[1])
                            .iter()
                            .map(|v| SqlValue::Text(string(v)))
                            .collect();
                        c.execute(&string(&row[0]), rusqlite::params_from_iter(params))?;
                    }
                    Ok(())
                })
                .unwrap();
            }
            "inspect" => {
                use pietto_execution::execution::_inspection;
                let job = value(get(&line, "job"));
                // As inspect_job passes it: a lone surrogate is no identity (JOB_UNKNOWN) either.
                let job = job.text().unwrap_or_default();
                let got = match _inspection::_observe(inspected.as_ref().unwrap(), job) {
                    Ok(o) => {
                        let pairs = |p: &[(i64, i64)]| {
                            p.iter()
                                .map(|(a, b)| format!("{a},{b}"))
                                .collect::<Vec<_>>()
                        };
                        format!(
                            "{:?}",
                            (
                                &o.job,
                                o.revision,
                                o.generations
                                    .iter()
                                    .map(|g| (
                                        &g.identity,
                                        &g.route,
                                        &g.isolation,
                                        &g.checkpoint,
                                        g.frontier,
                                        pairs(&g.committed),
                                        pairs(&g.holes),
                                        g.observed_end,
                                        &g.closings,
                                    ))
                                    .collect::<Vec<_>>(),
                            )
                        )
                    }
                    Err(pietto_jobs::_project::project_job_workspace::JobError::Store(e)) => {
                        format!("error {}", e.0)
                    }
                    Err(e) => panic!("{at}: {e:?}"),
                };
                let out = items(get(&line, "out"));
                let want = match string(&out[0]).as_str() {
                    "error" => format!("error {}", string(&out[1])),
                    _ => {
                        let pairs = |p: &Json| {
                            items(p)
                                .iter()
                                .map(|x| format!("{},{}", int(&items(x)[0]), int(&items(x)[1])))
                                .collect::<Vec<_>>()
                        };
                        format!(
                            "{:?}",
                            (
                                &string(&out[1]),
                                int(&out[2]),
                                items(&out[3])
                                    .iter()
                                    .map(|g| {
                                        let g = items(g);
                                        (
                                            string(&g[0]),
                                            string(&g[1]),
                                            string(&g[2]),
                                            opt(&g[3]),
                                            int(&g[4]),
                                            pairs(&g[5]),
                                            pairs(&g[6]),
                                            match &g[7] {
                                                Json::Null => None,
                                                v => Some(int(v)),
                                            },
                                            items(&g[8]).iter().map(string).collect::<Vec<_>>(),
                                        )
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        )
                    }
                };
                assert_eq!(got, want, "{at}");
            }
            "text_holds" => {
                let hex = string(get(&line, "raw"));
                let raw: Vec<u8> = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect();
                let longest =
                    opt(get(&line, "longest")).map(|n| n.parse::<i64>().unwrap_or(i64::MAX));
                assert_eq!(
                    _sqlite::_text_holds(&raw, longest),
                    flag(get(&line, "out")),
                    "{at}"
                );
            }
            "attempt" => {
                let case = string(get(&line, "case"));
                let root = base.join("attempts");
                std::fs::create_dir_all(&root).unwrap();
                let path = root.join(format!("{case}.db"));
                let file = items(get(&line, "file"));
                match string(&file[0]).as_str() {
                    "sql" | "wal_dir" => {
                        let c = rusqlite::Connection::open(&path).unwrap();
                        for statement in items(&file[1]) {
                            c.execute_batch(&string(statement)).unwrap();
                        }
                        drop(c);
                        if string(&file[0]) == "wal_dir" {
                            std::fs::create_dir(format!("{}-wal", path.display())).unwrap();
                        }
                    }
                    "bytes" => {
                        let hex = string(&file[1]);
                        let bytes: Vec<u8> = (0..hex.len())
                            .step_by(2)
                            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                            .collect();
                        std::fs::write(&path, bytes).unwrap();
                    }
                    _ => {}
                }
                let seconds = pyvalue::float::fromhex(&pystr(get(&line, "seconds"))).unwrap();
                let prepare = |template: &Template| {
                    _sqlite::prepare(
                        template,
                        &SQLiteFileInput {
                            path: Value::Str(PyStr::from(path.to_str().unwrap())),
                        },
                        &ExecutionLimits {
                            seconds: Value::Float(seconds),
                            ..ExecutionLimits::default()
                        },
                        &Value::Str(PyStr::from("stable")),
                        &Value::None,
                        None,
                        &[],
                    )
                };
                let attempt = match TEMPLATE.with(prepare) {
                    Err(refusal) if !qualified_host => {
                        assert_eq!(fields(&refusal), unqualified_route, "{at}");
                        *counts.entry(kind).or_default() += 1;
                        continue;
                    }
                    attempt => {
                        assert!(qualified_host, "{at}: an attempt off the qualified build");
                        attempt.unwrap()
                    }
                };
                // The joined query reads only orders.id. The old checks of amount, note,
                // ok and price now apply exactly when the query reads those columns.
                let attempt = if matches!(
                    case.as_str(),
                    "declared"
                        | "declared_int"
                        | "missing_column"
                        | "bool_two"
                        | "null_float"
                        | "bad_utf8"
                        | "long_text"
                        | "text_100"
                        | "nul_text"
                ) {
                    assert!(attempt.open().is_ok(), "{at}: unread column");
                    attempt.close();
                    prepare(all_orders.get_or_init(|| joined_reading_all_orders(&base))).unwrap()
                } else {
                    attempt
                };
                let raised = |r: Result<(), Box<Raised>>| match r {
                    Ok(()) => vec!["opened".to_owned()],
                    Err(e) => vec!["raised".to_owned(), e.module, e.name, e.text],
                };
                let want_raised = |j: &Json| items(j).iter().map(string).collect::<Vec<_>>();
                let flags = |o: &pietto_exec::_project::project_execution::ExecutionOutcome| {
                    use pietto_exec::_project::project_execution::ExecutionFailure as F;
                    let failure = |f: &F| match f {
                        F::ExecutionFailureBase(f) => {
                            format!("{:?}", (&f.phase, &f.kind, &f.sqlstate))
                        }
                        F::MySQLFailure(_) => "mysql".to_owned(),
                    };
                    format!(
                        "{:?}",
                        (
                            (&o.source, &o.transaction, &o.delivery, &o.cleanup),
                            (o.rows, o.batches, o.bytes),
                            o.primary.as_ref().map(failure),
                            o.cleanup_failures.iter().map(failure).collect::<Vec<_>>(),
                            (o.cancel_requested, o.cancel_sent, o.cancel_observed),
                        )
                    )
                };
                let want_outcome = |j: &Json| {
                    let o = items(j);
                    let failure = |f: &Json| match f {
                        Json::Null => None,
                        f => {
                            let f = items(f);
                            Some(format!("{:?}", (string(&f[0]), string(&f[1]), opt(&f[2]))))
                        }
                    };
                    format!(
                        "{:?}",
                        (
                            (string(&o[0]), string(&o[1]), string(&o[2]), string(&o[3])),
                            (int(&o[4]), int(&o[5]), int(&o[6])),
                            failure(&o[7]),
                            items(&o[8]).iter().filter_map(failure).collect::<Vec<_>>(),
                            (flag(&o[9]), flag(&o[10]), flag(&o[11])),
                        )
                    )
                };
                for step in items(get(&line, "steps")) {
                    if string(step) == "cancel" {
                        let reply = attempt.cancel(false);
                        let want = get(&line, "cancel");
                        assert_eq!(
                            [reply.requested, reply.sent, reply.observed, reply.late],
                            ["requested", "sent", "observed", "late"].map(|k| flag(get(want, k))),
                            "{at}"
                        );
                    } else {
                        attempt.close();
                    }
                }
                // Ordinary tables and simple views are now supported. Run their own files
                // and steps, but require the same recorded lifecycle as for the STRICT table.
                if case == "valid" {
                    valid_attempt = Some(line.clone());
                }
                let expected = if matches!(case.as_str(), "not_strict" | "view") {
                    valid_attempt.as_ref().expect("valid attempt vector")
                } else {
                    &line
                };
                // 0.2.3 grouped these failures with the other object, column and value checks.
                let open = get(expected, "open");
                let open = match case.as_str() {
                    "absent" => reworded(
                        open,
                        "SQLITE_SOURCE_OBJECT",
                        "SQLITE_SOURCE_RELATION_MISSING",
                    ),
                    "missing_column" => reworded(
                        open,
                        "SQLITE_SOURCE_COLUMNS",
                        "SQLITE_SOURCE_COLUMN_MISSING",
                    ),
                    "declared" => {
                        reworded(open, "SQLITE_SOURCE_COLUMNS", "SQLITE_SOURCE_COLUMN_TYPE")
                    }
                    "null_float" => reworded(open, "SQLITE_SOURCE_VALUES", "SQLITE_SOURCE_NULL"),
                    _ => open.clone(),
                };
                assert_eq!(raised(attempt.open()), want_raised(&open), "{at}");
                assert_eq!(
                    flags(&attempt.outcome()),
                    want_outcome(get(expected, "outcome")),
                    "{at}"
                );
                assert_eq!(
                    raised(attempt.open()),
                    want_raised(get(expected, "again")),
                    "{at}"
                );
                attempt.close();
                assert_eq!(
                    flags(&attempt.outcome()),
                    want_outcome(get(expected, "closed")),
                    "{at}"
                );
            }
            "prepare" => {
                let given: Vec<Value> = items(get(&line, "limits")).iter().map(value).collect();
                let limits = ExecutionLimits {
                    batch_rows: given[0].clone(),
                    batch_bytes: given[1].clone(),
                    max_rows: given[2].clone(),
                    max_bytes: given[3].clone(),
                    seconds: given[4].clone(),
                    second_run: Value::Bool(true),
                };
                let parameters = match value(get(&line, "parameters")) {
                    Value::None => None,
                    Value::Dict(pairs) => Some(pairs),
                    other => panic!("parameters {other:?}"),
                };
                // The fixture template was compiled under `&[]`.
                let other = [CompiledValue::Str("x".to_owned())];
                let supported: &[CompiledValue] = if flag(get(&line, "compatible")) {
                    &[]
                } else {
                    &other
                };
                let got = _sqlite::prepare(
                    &TEMPLATE.with(Template::clone),
                    &SQLiteFileInput {
                        path: value(get(&line, "path")),
                    },
                    &limits,
                    &value(get(&line, "isolation")),
                    &value(get(&line, "values")),
                    parameters.as_deref(),
                    supported,
                );
                let out = items(get(&line, "out"));
                match (string(&out[0]).as_str(), got) {
                    ("refused", Err(refusal)) => {
                        assert_eq!(
                            fields(&refusal),
                            expected(&Json::Array(out[1..].to_vec())),
                            "{at}"
                        );
                    }
                    // Defence 9 is the last check: off the qualified build it refuses each attempt.
                    ("attempt", Err(refusal)) if !qualified_host => {
                        assert_eq!(fields(&refusal), unqualified_route, "{at}");
                    }
                    ("attempt", Ok(attempt)) if qualified_host => {
                        assert_eq!(under_cwd(attempt._path.clone()), pystr(&out[1]), "{at}");
                        assert_eq!(attempt._arguments.len(), items(&out[2]).len(), "{at}");
                        let want = items(&out[3]);
                        // shortcut (as `verified`): a count past i64 saturates.
                        let count = |j: &Json| {
                            let n: i128 = string(j).parse().unwrap();
                            i64::try_from(n).unwrap_or(if n < 0 { i64::MIN } else { i64::MAX })
                        };
                        let l = &attempt.limits;
                        assert_eq!(
                            [l.batch_rows, l.batch_bytes, l.max_rows, l.max_bytes],
                            [
                                count(&want[0]),
                                count(&want[1]),
                                count(&want[2]),
                                count(&want[3])
                            ],
                            "{at}"
                        );
                        assert_eq!(
                            l.seconds.to_bits(),
                            pyvalue::float::fromhex(&pystr(&want[4])).unwrap().to_bits(),
                            "{at}"
                        );
                        assert_eq!(attempt.attempt.len(), 32, "{at}");
                    }
                    (want, got) => panic!("{at}: want {want}, got {:?}", got.map(|a| a.attempt)),
                }
            }
            "path" => {
                let got = _sqlite::_path(&value(get(&line, "value"))).map(under_cwd);
                let want = match get(&line, "out") {
                    Json::Null => None,
                    out => Some(pystr(out)),
                };
                assert_eq!(got, want, "{at}");
            }
            "constants" => {
                let strings = |key| {
                    items(get(&line, key))
                        .iter()
                        .map(string)
                        .collect::<Vec<_>>()
                };
                // Keep the authorizer check independent of the emitter's tables. The
                // oracle predates these scalar, aggregate and window calls.
                // Both median and the continuous percentile use percentile_cont.
                let mut calls = strings("sqlite_calls");
                for name in [
                    "coalesce",
                    "date",
                    "datetime",
                    "glob",
                    "instr",
                    "json_extract",
                    "length",
                    "lower",
                    "upper",
                    "nullif",
                    "percentile_cont",
                    "replace",
                    "round",
                    "sign",
                    "strftime",
                    "string_agg",
                    "substr",
                    "trim",
                    "unixepoch",
                    "cume_dist",
                    "first_value",
                    "lag",
                    "last_value",
                    "lead",
                    "nth_value",
                    "ntile",
                    "percent_rank",
                ] {
                    calls.push(name.to_owned());
                }
                calls.sort_unstable();
                assert_eq!(_sqlite::CALLS.iter().cloned().collect::<Vec<_>>(), calls);
                let pairs = |key| {
                    items(get(&line, key))
                        .iter()
                        .map(|pair| (string(&items(pair)[0]), opt(&items(pair)[1])))
                        .collect::<Vec<_>>()
                };
                let owned = |(name, value): (&str, Option<&str>)| {
                    (name.to_owned(), value.map(str::to_owned))
                };
                let mut tags = pairs("sqlite_tags");
                tags.extend([
                    owned(("sqlite_blob", Some("Bytes"))),
                    owned(("sqlite_date_text", Some("Date"))),
                    owned(("sqlite_timestamp_text_us", Some("Timestamp"))),
                    owned(("sqlite_uuid_blob", Some("UUID"))),
                    owned(("sqlite_decimal_integer", Some("Decimal"))),
                    owned(("sqlite_decimal_real", Some("Decimal"))),
                    owned(("sqlite_decimal_text", Some("Decimal"))),
                    // The values of an Instant are those of a Timestamp, or its microseconds.
                    owned(("sqlite_instant_text_us", Some("Timestamp"))),
                    owned(("sqlite_instant_integer_us", Some("Int"))),
                ]);
                tags.sort_unstable();
                assert_eq!(
                    _sqlite::_TAGS
                        .iter()
                        .map(|(kind, tag)| owned((kind, Some(tag))))
                        .collect::<Vec<_>>(),
                    tags
                );
                // The attempt's own limits give the other four values.
                let mut read_back = pairs("duckdb_read_back");
                read_back.retain(|(name, _)| {
                    !["max_memory", "memory_limit", "threads", "worker_threads"]
                        .contains(&name.as_str())
                });
                // The Python route left DuckDB the computer's own time zone.
                let last = (read_back.iter())
                    .position(|(name, _)| name == "temp_directory")
                    .expect("temp_directory");
                read_back.insert(last + 1, owned(("TimeZone", Some("UTC"))));
                assert_eq!(
                    _duckdb::READ_BACK
                        .iter()
                        .copied()
                        .map(owned)
                        .collect::<Vec<_>>(),
                    read_back
                );
                assert_eq!(
                    _sqlite::MAX_FILE_BYTES,
                    int(get(&line, "sqlite_max_file_bytes"))
                );
            }
            kind => panic!("unknown kind {kind}"),
        }
        *counts.entry(kind).or_default() += 1;
    }
    eprintln!("{counts:?}");
    assert!(counts.get("classify").copied().unwrap_or(0) > 2000);
    assert!(counts.get("prelude").copied().unwrap_or(0) > 900);
    assert_eq!(counts.get("prelude_waiting").copied(), None);
    assert!(counts.get("bound").copied().unwrap_or(0) > 600);
    assert_eq!(counts.get("constants").copied(), Some(1));
    assert!(counts.get("workspace").copied().unwrap_or(0) >= 10);
    assert!(counts.get("sink").copied().unwrap_or(0) >= 40);
    assert_eq!(counts.get("file").copied(), Some(35));
    let inspect = if qualified_host {
        "inspect"
    } else {
        "inspect unqualified"
    };
    assert_eq!(counts.get(inspect).copied(), Some(7));
    assert_eq!(counts.get("prepare").copied(), Some(91));
    assert_eq!(counts.get("attempt").copied(), Some(26));
    let _ = std::fs::remove_dir_all(&base);
}

/// Lays lane jobs' capture fixture (`pre`, then `sql` under a claimed publisher) of a fixture line
/// into a fresh profiled v7 workspace `<base>/<name>`, as the dump's `inspections` lays it.
fn lay_fixture(
    base: &str,
    name: &str,
    line: &Json,
) -> (
    Arc<pietto_jobs::_project::project_job_workspace::Workspace>,
    Arc<pietto_jobs::_project::project_job_store::Publisher>,
) {
    use pietto_jobs::_project::project_job_store as st;
    use pietto_jobs::_project::project_job_workspace as w;
    let profile = w::storage_profile(base).unwrap();
    let (root, parent, name) = w::_canonical_root(&format!("{base}/{name}")).unwrap();
    let opened = Arc::new(
        w::_create_profiled(
            root,
            parent,
            name,
            w::DEFAULT_BUDGET,
            5.0,
            w::FORMAT_V7,
            profile,
        )
        .unwrap(),
    );
    let sql = |c: &rusqlite::Connection, statement: &Json, params: Vec<SqlValue>| {
        c.execute(&string(statement), rusqlite::params_from_iter(params))
            .map(|_| ())
            .map_err(w::JobError::from)
    };
    let param = |v: &Json| match v {
        Json::Int(_) => SqlValue::Integer(int(v)),
        Json::Null => SqlValue::Null,
        v => SqlValue::Text(string(v)),
    };
    w::write(&opened, |c| {
        for row in items(get(line, "pre")) {
            let row = items(row);
            sql(c, &row[0], items(&row[1]).iter().map(param).collect())?;
        }
        Ok(())
    })
    .unwrap();
    let publisher =
        st::claim_publisher(&opened, &string(get(line, "job")), &st::new_operation()).unwrap();
    w::write(&opened, |c| {
        for row in items(get(line, "sql")) {
            let row = items(row);
            let params = items(&row[2])
                .iter()
                .map(|v| match v {
                    Json::Str(t) if t.as_str() == Some("@E") => SqlValue::Integer(publisher.epoch),
                    Json::Str(t) if t.as_str() == Some("@I") => {
                        SqlValue::Text(publisher.instance.clone())
                    }
                    v => param(v),
                })
                .collect();
            sql(c, &row[1], params)?;
        }
        Ok(())
    })
    .unwrap();
    (opened, publisher)
}

/// D39-1: `execute(route="postgres_rows")` hands the premise's `schemas` on unchanged, so a
/// non-tuple reaches `verify_postgres_deployment`'s scope refusal. The oracle's answers
/// (`venv-191f0eed-exec`, the `postgres-project` fixture, an unopened handle: no I/O).
#[test]
fn postgres_premise_schemas_match_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    use pietto_execution::execution::_handle;
    let s = |text: &str| Value::Str(PyStr::from(text));
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: Value::Int(5432_i64.into()),
        database: s("app"),
        user: s("reader"),
        password: s("pw"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })));
    let supported: Vec<_> = (pietto_project_base::_project::project_compiled_schema::VERSIONS)
        .iter()
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let other = |type_name: &str, repr: &str| Value::Other {
        type_name: type_name.to_owned(),
        repr: repr.to_owned(),
    };
    let scope = Some(vec![
        Some("PIE-R1002".to_owned()),
        Some("INPUT_INVALID".to_owned()),
        Some("premise_scope_mismatch".to_owned()),
        None,
        None,
        Some("ExecutionError".to_owned()),
    ]);
    for (schemas, expected) in [
        (other("list", "['fixture']"), scope.clone()),
        (Value::None, scope.clone()),
        (Value::Tuple(vec![s("fixture"), s("pg_catalog")]), None),
        (
            Value::Tuple(vec![s("fixture"), Value::Int(1_i64.into())]),
            scope.clone(),
        ),
        (
            Value::Dict(vec![
                (s("fixture"), Value::Int(1_i64.into())),
                (s("pg_catalog"), Value::Int(2_i64.into())),
            ]),
            scope.clone(),
        ),
        (s("pg_catalog"), scope.clone()),
    ] {
        let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
            PostgresDeploymentPremise {
                schemas: schemas.clone(),
                verify: pietto_execution::py::Value::Str("trust".into()),
            },
        )));
        let result = _handle::execute(
            &Value::Object(Instance::CompiledQuery(Arc::new(query("postgres", "live")))),
            &s("postgres_rows"),
            &access,
            &premise,
            &Value::Object(Instance::ExecutionLimits(Arc::new(
                ExecutionLimits::default(),
            ))),
            &s("stable"),
            &Value::None,
            &Value::None,
            &Value::None,
            &supported,
        );
        let actual = match result {
            Ok(handle) => {
                assert_eq!(
                    (handle.route(), handle.closed()),
                    ("postgres_rows".to_owned(), false)
                );
                handle.close();
                None
            }
            Err(e) => Some(fields(&e.failure)),
        };
        assert_eq!(actual, expected, "{schemas:?}");
    }
}

/// l3dropfix: the postgres_rows attempt's own thread as the shell reads it (`take_thread`): the
/// deadline timer (a `threading.Timer`, daemon as its opener), taken once, whose receiver disconnects when the timer's thread ends. The server here accepts
/// and never answers, so the timer fires (0.5 s) while the startup still waits (connect timeout
/// 2 s) and the attempt fails at that timeout; no thread is left behind.
#[test]
fn postgres_deadline_timer_thread() {
    if clean::rerun_clean() {
        return;
    }
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    use pietto_execution::execution::_handle;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            held.push(stream);
        }
    });
    let s = |text: &str| Value::Str(PyStr::from(text));
    let access = Value::Object(Instance::PostgresAccess(Arc::new(PostgresAccess {
        host: s("127.0.0.1"),
        port: Value::Int(i64::from(port).into()),
        database: s("app"),
        user: s("reader"),
        password: s("pw"),
        sslmode: s("disable"),
        ca_file: Value::None,
    })));
    let supported: Vec<_> = (pietto_project_base::_project::project_compiled_schema::VERSIONS)
        .iter()
        .map(|v| CompiledValue::Int(*v))
        .chain([CompiledValue::Str("0".repeat(64))])
        .collect();
    let premise = Value::Object(Instance::PostgresDeploymentPremise(Arc::new(
        PostgresDeploymentPremise {
            schemas: Value::Tuple(vec![s("fixture"), s("pg_catalog")]),
            verify: pietto_execution::py::Value::Str("trust".into()),
        },
    )));
    let limits = ExecutionLimits {
        seconds: Value::Float(0.5),
        ..ExecutionLimits::default()
    };
    let handle = _handle::execute(
        &Value::Object(Instance::CompiledQuery(Arc::new(query("postgres", "live")))),
        &s("postgres_rows"),
        &access,
        &premise,
        &Value::Object(Instance::ExecutionLimits(Arc::new(limits))),
        &s("stable"),
        &Value::None,
        &Value::None,
        &Value::None,
        &supported,
    )
    .expect("an unopened handle");
    assert!(
        handle._owner.take_thread().is_none(),
        "no thread before opening"
    );
    let started = std::time::Instant::now();
    assert!(handle.__enter__().is_err(), "the startup never completes");
    let failed = started.elapsed();
    let outcome = handle.outcome();
    assert!(handle.closed() && outcome.deadline_expired, "{outcome:?}");
    let thread = handle._owner.take_thread().expect("the timer ran");
    assert!(!thread.daemon);
    assert_eq!(
        thread.ended.recv_timeout(std::time::Duration::ZERO),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected),
        "the timer's thread ended before the attempt closed ({failed:?})"
    );
    assert!(handle._owner.take_thread().is_none(), "taken once");
}

/// 0.2.3's `ManagedBatch` behind a stored batch: its schema capsule is the binding's, and
/// `__arrow_c_array__(requested_schema)` takes only that schema; any other request (another
/// schema, a capsule that does not import) is `batch_failure(ResultError("INTEROP_REQUEST"))`.
fn stored_request(managed: &pietto_execution::execution::_handle::Managed) {
    use arrow_schema::{ArrowError, Field, Schema};
    let schema = managed
        .__arrow_c_schema__()
        .expect("a stored batch's schema");
    assert_eq!(schema, managed.batch().schema());
    managed._request(None).expect("no request");
    managed
        ._request(Some(Ok(schema.as_ref().clone())))
        .expect("the binding's schema");
    let renamed = |f: &Field| f.clone().with_name(format!("{}_x", f.name()));
    let nullable = |f: &Field| f.clone().with_nullable(!f.is_nullable());
    let fields = |change: &dyn Fn(&Field) -> Field| {
        let changed: Vec<Field> = schema.fields().iter().map(|f| change(f)).collect();
        Schema::new(changed).with_metadata(schema.metadata().clone())
    };
    for requested in [
        Ok(fields(&renamed)),
        Ok(fields(&nullable)),
        Err(ArrowError::CDataInterface(
            "Not an ArrowSchema object".to_owned(),
        )),
    ] {
        let error = managed
            ._request(Some(requested))
            .expect_err("a refused request");
        let refusal = errors::batch_failure(&error);
        let shown = (refusal.code.as_str(), refusal.category.as_str());
        assert_eq!(shown, ("PIE-R4003", "BATCH_TRANSFER"));
        assert_eq!(refusal.detail.as_deref(), Some("internal_interop_request"));
        assert_eq!(refusal.cause.as_deref(), Some("ResultError"));
    }
    // A closed `ManagedBatch` (its other holder closed it) refuses both exports: INTEROP_CLOSED.
    let pietto_execution::execution::_handle::Managed::Stored(stored) = managed else {
        panic!("a stored batch")
    };
    let twin = pietto_execution::execution::_handle::Managed::stored(
        stored.batch.clone(),
        stored.window.clone(),
        stored.captured.clone(),
    );
    twin.clone().close();
    for error in [
        twin.__arrow_c_schema__().expect_err("closed"),
        twin._request(None).expect_err("closed"),
    ] {
        let refusal = errors::batch_failure(&error);
        assert_eq!(refusal.code, "PIE-R4002");
        assert_eq!(refusal.detail.as_deref(), Some("closed_batch_not_admitted"));
    }
}

/// The saved queries predate nullability inference for comparisons, AND, OR and multiplication.
/// Their operands precede their uses. Propagate the declared nullability to just those unknown
/// operations and the ports carrying their values. No output of these queries changes.
fn saved_types(description: &mut Description) {
    use CompiledValue::{Address, Bool, Str, Tuple};

    let mut nullable = std::collections::HashMap::new();
    for parameter in description
        .records()
        .filter(|r| r.address.kind == "parameter")
    {
        let Bool(is_nullable) = parameter.get("nullable").unwrap() else {
            panic!("parameter nullability")
        };
        nullable.insert(Address(parameter.address.clone()), *is_nullable);
    }
    for record in description
        .members
        .iter_mut()
        .flat_map(|(_, records)| records)
    {
        let address = Address(record.address.clone());
        let slot = match record.address.kind.as_str() {
            "read" | "parameter_read" => {
                nullable.insert(address, nullable[&record.values[0]]);
                continue;
            }
            "port" => 4,
            "operation" => 2,
            _ => continue,
        };
        let [tag, Str(word)] = record.values[slot].tuple().unwrap() else {
            panic!("a logical type")
        };
        if word != "unknown" {
            assert!(matches!(word.as_str(), "nullable" | "non_null"));
            nullable.insert(address, word == "nullable");
            continue;
        }
        let value = if record.address.kind == "port" {
            nullable[record.get("source").unwrap()]
        } else {
            let op = record.get("operator").unwrap();
            assert!(
                op.tuple().unwrap()[0] == CompiledValue::str("comparison")
                    || ["and", "or", "*"].iter().any(|s| op.is_pair("binary", s))
            );
            let [a, b] = record.get("operands").unwrap().tuple().unwrap() else {
                panic!("two operands")
            };
            nullable[a] || nullable[b]
        };
        let word = CompiledValue::str(if value { "nullable" } else { "non_null" });
        let fixed = Tuple(vec![tag.clone(), word]);
        Arc::make_mut(record).values[slot] = fixed;
        nullable.insert(address, value);
    }
}

/// The store's test seam for the oracle's jobs, whose bytes are the recorded text of their
/// compiled descriptions; None for a query bundle.
fn recorded_job(bundle: &QueryBundle) -> Option<Arc<ExecutionTemplate>> {
    let raw = std::str::from_utf8(&bundle.payload).ok()?;
    if !raw.starts_with(r#"{"format":"pietto.compiled-execution."#) {
        return None;
    }
    let (mut description, _) =
        recorded_payload::decode(recorded_orders::placed(raw).as_bytes()).ok()?;
    saved_types(&mut description);
    let supported = description.compatibility.clone();
    let check = Arc::new(DescriptionCheckImpl(ExecArtifactPortImpl));
    let description = recorded_reliances::relied(description);
    let root = CompiledProjectInput::new(Arc::new(description), check).ok()?;
    // Every recorded IPC frame binds the original bundle pin and the full output shape.
    root.bundle.get_or_init(|| Arc::new(bundle.clone()));
    prepare_compiled_template(&root, &supported).ok()
}

/// `tools/execution/dump_saved_read.py`: saved reads, verified exports and local publication
/// through the public calls, over its copies of the reader workspaces (each run copies them
/// afresh: the steps write). Identities minted at run time are numbered in order of appearance.
#[test]
fn saved_reads_match_the_oracle() {
    pietto_jobs::_project::forge_seam::RECORDED_JOB.get_or_init(|| recorded_job);
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let dump = stored_dump("PIETTO_SAVED_READ_VECTORS", "saved");
    let work = concat!(env!("CARGO_TARGET_TMPDIR"), "/saved-read");
    // Off the qualified build the oracle's refusals before the store stand; the rest refuse.
    let qualified = _sqlite::qualified_build();
    let (mut total, mut equal, mut refused) = (0, 0, 0);
    for text in dump.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(text),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let line = words::public(line);
        let _ = std::fs::remove_dir_all(work);
        std::fs::create_dir_all(work).unwrap();
        let mut roots = std::collections::HashMap::new();
        for which in ["src", "pub"] {
            let root = format!("{work}/{which}");
            let copied = std::process::Command::new("cp")
                .args(["-a", &string(get(&line, which)), &root])
                .status()
                .unwrap();
            assert!(copied.success());
            roots.insert(which, root);
        }
        let supported: Vec<CompiledValue> = (items(get(&line, "supported")).iter())
            .map(|item| match item {
                Json::Int(n) => CompiledValue::Int(n.decimal_unlimited().parse().unwrap()),
                other => CompiledValue::Str(string(other)),
            })
            .collect();
        let mut run = saved::Run {
            roots,
            supported,
            held: Default::default(),
        };
        let (mut seen_o, mut seen_r) = (vec![], vec![]);
        for step in items(get(&line, "steps")) {
            let step = items(step);
            let name = string(&step[0]);
            let (actual, batch) = run.step(&name, &string(&step[1]), &step[2]);
            let expected = match name.as_str() {
                // 0.2.3 gave the store's bound of `batch_rows` the word of `seconds`.
                "open batch rows huge" => {
                    reworded(&step[3], "seconds_out_of_range", "batch_rows_out_of_range")
                }
                _ => saved::batch_checked(&step[3], batch.as_ref()),
            };
            let (expected, actual) = (
                saved::numbered(&expected, &mut seen_o),
                saved::numbered(&actual, &mut seen_r),
            );
            total += 1;
            if expected == actual {
                equal += 1;
            } else if !qualified && unqualified_step(&actual) {
                refused += 1;
            } else {
                eprintln!("DIFF {name}\n  oracle: {expected:?}\n  rust:   {actual:?}");
            }
        }
    }
    eprintln!("saved reads (qualified build: {qualified}): {equal}/{total}, {refused} refused");
    assert!(
        total > 0 && (qualified || refused > 0),
        "no saved-read steps"
    );
    assert_eq!(equal + refused, total, "divergences");
}

mod saved {
    use super::{CompiledValue, Instance, Json, PyStr, Value, WorkspaceRef, get, items, string};
    use arrow_array::RecordBatch;
    use pietto_execution::execution::_errors::RequestRejected;
    use pietto_execution::execution::_publication;
    use pietto_execution::execution::_saved_read::{self, SavedRead};
    use pietto_execution::execution::_verified_export::{self, VerifiedExport};
    use pietto_execution::execution::_workspace::OperationReply;
    use pietto_execution::py::SavedBatchOrSavedReadEnd;
    use std::collections::HashMap;
    use std::sync::Arc;

    pub enum Held {
        Reader(SavedRead),
        Item(SavedBatchOrSavedReadEnd),
        Export(VerifiedExport),
        Done,
    }

    pub struct Run {
        pub roots: HashMap<&'static str, String>,
        pub supported: Vec<CompiledValue>,
        pub held: HashMap<String, Held>,
    }

    pub fn s(text: &str) -> Json {
        Json::Str(PyStr::from(text))
    }
    fn int(n: i64) -> Json {
        Json::Int(pyvalue::PyInt::from(n))
    }
    pub fn opt(text: Option<&str>) -> Json {
        text.map_or(Json::Null, s)
    }
    pub fn rejected(e: &RequestRejected) -> Json {
        let f = &e.failure;
        Json::Array(vec![
            s("rejected"),
            s(&f.code),
            s(&f.category),
            opt(f.detail.as_deref()),
            opt(f.phase.as_deref()),
            opt(f.sqlstate.as_deref()),
            opt(f.cause.as_deref()),
        ])
    }
    /// `dump_saved_read.reply`.
    pub fn reply(r: &OperationReply) -> Json {
        let result = (r.result.iter())
            .map(|(k, v)| Json::Array(vec![Json::Str(k.clone()), v.clone()]))
            .collect();
        Json::Array(vec![
            s(&r.operation),
            s(&r.kind),
            s(&r.job),
            int(r.sequence),
            Json::Array(result),
            s(&r.observation),
        ])
    }

    /// The oracle's result with its batch's IPC hex replaced by `<ipc>` when it decodes to the
    /// batch this side delivered (`<ipc differs>` otherwise).
    pub fn batch_checked(expected: &Json, actual: Option<&RecordBatch>) -> Json {
        let Json::Array(parts) = expected else {
            return expected.clone();
        };
        if !matches!(parts.first(), Some(Json::Str(k)) if matches!(k.as_str(), Some("batch" | "result")))
        {
            return expected.clone();
        }
        let hex = string(parts.last().unwrap());
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let oracle = arrow_ipc::reader::StreamReader::try_new(std::io::Cursor::new(bytes), None)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        let mut parts = parts.clone();
        let same = actual.is_some_and(|actual| {
            oracle.columns() == actual.columns()
                && oracle.schema().fields() == actual.schema().fields()
        });
        *parts.last_mut().unwrap() = s(if same { "<ipc>" } else { "<ipc differs>" });
        Json::Array(parts)
    }

    /// Each whole-string identity (`kind-` and 32 hex digits) as its order of appearance.
    pub fn numbered(json: &Json, seen: &mut Vec<String>) -> Json {
        match json {
            Json::Str(text) => {
                let text = text.as_str().unwrap_or_default();
                let identity = text.split_once('-').is_some_and(|(kind, hex)| {
                    (2..=4).contains(&kind.len())
                        && kind.bytes().all(|b| b.is_ascii_lowercase())
                        && hex.len() == 32
                        && hex
                            .bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                });
                if !identity {
                    return json.clone();
                }
                let n = seen.iter().position(|t| t == text).unwrap_or_else(|| {
                    seen.push(text.to_owned());
                    seen.len() - 1
                });
                s(&format!("<id {n}>"))
            }
            Json::Array(items) => Json::Array(items.iter().map(|i| numbered(i, seen)).collect()),
            other => other.clone(),
        }
    }

    impl Run {
        fn value(&self, json: &Json) -> Value {
            let parts = items(json);
            if string(&parts[0]) != "ws" {
                return super::value(json);
            }
            let which = string(&parts[1]);
            let (root, identity) = match which.as_str() {
                "other" => (&self.roots["src"], format!("ws-{}", "0".repeat(32))),
                which => (&self.roots[which], string(&parts[2])),
            };
            Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
                root: root.clone(),
                identity,
            })))
        }

        /// One step's result and the batch it delivered.
        pub fn step(&mut self, name: &str, call: &str, args: &Json) -> (Json, Option<RecordBatch>) {
            let a = |key: &str| self.value(get(args, key));
            let held_name = |key: &str| string(&items(get(args, key))[1]);
            let mut batch = None;
            let missing = |key: &str| -> Option<Json> {
                let held = held_name(key);
                (!self.held.contains_key(&held)).then(|| Json::Array(vec![s("missing"), s(&held)]))
            };
            let supported = &self.supported;
            let (shown, keep) = match call {
                "open" => match _saved_read::open_saved_read(
                    &a("workspace"),
                    &a("job"),
                    &a("generation"),
                    &a("checkpoint"),
                    &a("consumer"),
                    &a("register_operation"),
                    &a("open_operation"),
                    &a("expected_pin"),
                    &a("accepted_producer"),
                    &a("accepted_compatibility"),
                    &a("values"),
                    &a("scope"),
                    &a("extent"),
                    &a("purpose"),
                    &a("route"),
                    &a("batch_rows"),
                    &a("seconds"),
                    &a("parameters"),
                    supported,
                ) {
                    Ok(reader) => (
                        Json::Array(vec![s("SavedRead")]),
                        Some(Held::Reader(reader)),
                    ),
                    Err(e) => (rejected(&e), None),
                },
                "release" => match _saved_read::release_saved_read(
                    &a("workspace"),
                    &a("job"),
                    &a("generation"),
                    &a("checkpoint"),
                    &a("consumer"),
                    &a("operation"),
                    &a("expected_pin"),
                    &a("accepted_producer"),
                    &a("accepted_compatibility"),
                    &a("values"),
                    &a("scope"),
                    &a("extent"),
                    &a("purpose"),
                    &a("route"),
                    &a("batch_rows"),
                    &a("seconds"),
                    &a("parameters"),
                    supported,
                ) {
                    Ok(r) => (prefixed("reply", reply(&r)), Some(Held::Done)),
                    Err(e) => (rejected(&e), None),
                },
                "export" => match _verified_export::verified_export(
                    &a("workspace"),
                    &a("job"),
                    &a("generation"),
                    &a("checkpoint"),
                    &a("scope"),
                    &a("extent"),
                    &a("purpose"),
                    &a("route"),
                    &a("values"),
                    &a("expected_pin"),
                    &a("accepted_producer"),
                    &a("accepted_compatibility"),
                    &a("seconds"),
                    &a("batch_rows"),
                    &a("parameters"),
                    supported,
                ) {
                    Ok(e) => (
                        Json::Array(vec![s("VerifiedExport")]),
                        Some(Held::Export(e)),
                    ),
                    Err(e) => (rejected(&e), None),
                },
                "publish" => match _publication::publish_saved_generation(
                    &a("workspace"),
                    &a("job"),
                    &a("generation"),
                    &a("checkpoint"),
                    &a("closing"),
                    &a("purpose"),
                    &a("route"),
                    &a("isolation"),
                    &a("values"),
                    &a("expected_pin"),
                    &a("accepted_producer"),
                    &a("accepted_compatibility"),
                    &a("seconds"),
                    &a("operation"),
                    &a("parameters"),
                    supported,
                ) {
                    Ok(p) => (
                        Json::Array(vec![
                            s("publication"),
                            s(&p.workspace),
                            p.operation.as_deref().map_or(Json::Null, reply),
                            opt(p.job.as_deref()),
                            opt(p.generation.as_deref()),
                            opt(p.checkpoint.as_deref()),
                            opt(p.closing.as_deref()),
                            p.extent.map_or(Json::Null, int),
                            opt(p.retention.as_deref()),
                            s(&p.terminal),
                        ]),
                        Some(Held::Done),
                    ),
                    Err(e) => (rejected(&e), None),
                },
                "next" | "ack" | "close" | "exit" => {
                    if let Some(missing) = missing("reader") {
                        return (missing, None);
                    }
                    let Some(Held::Reader(reader)) = self.held.get(&held_name("reader")) else {
                        panic!("{name}: not a reader")
                    };
                    match call {
                        "next" => match reader.next(&a("rows"), &a("operation")) {
                            Ok(SavedBatchOrSavedReadEnd::SavedBatch(b)) => {
                                crate::stored_request(&b.batch._managed);
                                batch = Some(b.batch._managed.batch().clone());
                                let shown = Json::Array(vec![
                                    s("batch"),
                                    s(&b.delivery),
                                    s(&b.generation),
                                    int(b.start),
                                    int(b.stop),
                                    int(b.batch.num_rows()),
                                    s("<ipc>"),
                                ]);
                                (
                                    shown,
                                    Some(Held::Item(SavedBatchOrSavedReadEnd::SavedBatch(b))),
                                )
                            }
                            Ok(SavedBatchOrSavedReadEnd::SavedReadEnd(e)) => (
                                Json::Array(vec![
                                    s("end"),
                                    s(&e.terminal),
                                    s(&e.generation),
                                    s(&e.checkpoint),
                                    int(e.extent),
                                    int(e.acknowledged),
                                ]),
                                Some(Held::Item(SavedBatchOrSavedReadEnd::SavedReadEnd(e))),
                            ),
                            Err(e) => (rejected(&e), None),
                        },
                        "ack" => {
                            let target = get(args, "batch");
                            let batch = match items(target) {
                                [tag, held] if string(tag) == "held" => {
                                    if let Some(missing) = missing("batch") {
                                        return (missing, None);
                                    }
                                    match self.held.get(&string(held)) {
                                        Some(Held::Item(SavedBatchOrSavedReadEnd::SavedBatch(
                                            b,
                                        ))) => Some(b.as_ref()),
                                        _ => None,
                                    }
                                }
                                _ => None,
                            };
                            match reader.ack(batch, &a("operation")) {
                                Ok(r) => (prefixed("reply", reply(&r)), Some(Held::Done)),
                                Err(e) => (rejected(&e), None),
                            }
                        }
                        "close" => match reader.close() {
                            Ok(()) => (Json::Array(vec![s("none")]), Some(Held::Done)),
                            Err(e) => (rejected(&e), None),
                        },
                        _ => match reader.__exit__() {
                            Ok(flag) => (Json::Array(vec![s("bool"), Json::Bool(flag)]), None),
                            Err(e) => (rejected(&e), None),
                        },
                    }
                }
                "export_next" | "export_close" => {
                    if let Some(missing) = missing("export") {
                        return (missing, None);
                    }
                    let Some(Held::Export(export)) = self.held.get(&held_name("export")) else {
                        panic!("{name}: not an export")
                    };
                    if call == "export_close" {
                        match export.close() {
                            Ok(()) => (Json::Array(vec![s("none")]), Some(Held::Done)),
                            Err(e) => (rejected(&e), None),
                        }
                    } else {
                        match export.__next__() {
                            Ok(Some(b)) => {
                                crate::stored_request(&b._managed);
                                batch = Some(b._managed.batch().clone());
                                let shown =
                                    Json::Array(vec![s("result"), int(b.num_rows()), s("<ipc>")]);
                                (shown, Some(Held::Done))
                            }
                            Ok(None) => (Json::Array(vec![s("stop")]), Some(Held::Done)),
                            Err(e) => (rejected(&e), None),
                        }
                    }
                }
                other => panic!("call {other}"),
            };
            if let Some(keep) = keep {
                self.held.insert(name.to_owned(), keep);
            }
            (shown, batch)
        }
    }

    fn prefixed(tag: &str, rest: Json) -> Json {
        let Json::Array(mut parts) = rest else {
            unreachable!()
        };
        parts.insert(0, s(tag));
        Json::Array(parts)
    }
}

/// `tools/execution/dump_r2.py`: `save_recoverable` and `recover` over the R2 query of the exec R2
/// corpus on each route, each step on a fresh copy of the oracle's workspace. A step that panics
/// is counted pending, and fails the test.
/// The archived job and its generation and operation inputs agree on the inferred non-null
/// type of `shifted` (`second.id + 1`) and the bundle's UTF-8 byte length. The saved frames
/// and the expected replies are the oracle's originals.
#[test]
fn r2_requests_match_the_oracle() {
    // The oracle venv had every pinned extra installed: the shell's answer is "met".
    let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
    let dump = stored_dump("PIETTO_R2_VECTORS", "r2");
    let work = concat!(env!("CARGO_TARGET_TMPDIR"), "/r2");
    // Off the qualified build the oracle's refusals before the store stand; the rest refuse.
    let qualified = _sqlite::qualified_build();
    let (mut total, mut equal, mut pending, mut refused) = (0, 0, 0, 0);
    for text in dump.lines() {
        let line = pyvalue::json_read::loads(
            &PyStr::from(text),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .unwrap();
        let line = words::public(line);
        let run = r2::Run::new(&line);
        for (n, step) in items(get(&line, "steps")).iter().enumerate() {
            let step = items(step);
            let name = string(&step[0]);
            let root = format!("{work}/{}-{n}", string(get(&line, "route")));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(work).unwrap();
            let copied = std::process::Command::new("cp")
                .args(["-a", &string(get(&line, "ws")), &root])
                .status()
                .unwrap();
            assert!(copied.success());
            run.store_bundle(&root);
            total += 1;
            let Some(actual) = run.step(&root, &string(&step[1]), &step[2]) else {
                pending += 1;
                continue;
            };
            let want = match name.as_str() {
                // 0.2.3 gave a route that reads another dialect the word of an unknown one.
                "save route other" | "recover route other" => {
                    reworded(&step[3], "route_not_admitted", "route_dialect_mismatch")
                }
                _ => step[3].clone(),
            };
            if actual == want {
                equal += 1;
            } else if !qualified && unqualified_step(&actual) {
                refused += 1;
            } else {
                eprintln!("DIFF {name}\n  oracle: {want:?}\n  rust:   {actual:?}");
            }
            let _ = std::fs::remove_dir_all(&root);
        }
    }
    eprintln!(
        "r2 requests (qualified build: {qualified}): {equal}/{} ({pending} pending, {refused} refused)",
        total - pending
    );
    assert!(
        total > 0 && pending == 0 && (qualified || refused > 0),
        "{pending} of {total} steps pending"
    );
    assert_eq!(equal + refused, total, "divergences");
}

/// The dump `variable` names (`tools/execution/dump_<name>.py`'s `--out`), else
/// `tests/fixtures/<name>.tar.xz` (that dump and every oracle workspace or corpus project it
/// names; `tools/l3tests/dump_fixtures.py`) unpacked under `CARGO_TARGET_TMPDIR`, `@WORK@` in the
/// dump replaced by that directory.
fn stored_dump(variable: &str, name: &str) -> String {
    if let Ok(path) = std::env::var(variable) {
        return std::fs::read_to_string(path).expect("the dump");
    }
    let work = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-work"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let archive = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("tests/fixtures/{name}.tar.xz"));
    let status = std::process::Command::new("tar")
        .arg("-xpJf")
        .arg(&archive)
        .arg("-C")
        .arg(&work)
        .status()
        .expect("tar runs");
    assert!(status.success(), "tar -xJf {}", archive.display());
    let work = std::fs::canonicalize(work).unwrap();
    let text = work.to_str().expect("a UTF-8 CARGO_TARGET_TMPDIR");
    assert!(
        !text.contains(['"', '\\']),
        "{text} is not a JSON string's text"
    );
    std::fs::read_to_string(work.join(format!("{name}.jsonl")))
        .expect("the dump")
        .replace("@WORK@", text)
}

mod r2 {
    use super::recorded_reliances::unrelied;
    use super::saved::{opt, rejected, reply, s};
    use super::{
        CompiledValue, Instance, Json, Key, MySQLAccess, MySQLDeploymentPremise, PostgresAccess,
        PostgresDeploymentPremise, PyStr, Value, WorkspaceRef, get, items, string, value,
    };
    use pietto_exec::_project::project_public_r2_proposal::R2SourceInput;
    use pietto_exec::py::ArtifactFields;
    use pietto_execution::execution::_access::ExecutionLimits;
    use pietto_execution::execution::_query::Template;
    use pietto_execution::execution::{_query, _r2};
    use pietto_project_base::_project::project_compiled_schema::content_pin;
    use pietto_project_base::_project::recorded_payload::encode;
    use std::collections::HashMap;
    use std::sync::Arc;

    pub struct Run {
        pub live: Value,
        pub loaded: Value,
        pub identity: String,
        pub job: Value,
        /// The query's bundle and the pin of the oracle's one.
        pub bundle: Arc<_query::QueryBundle>,
        pub recorded: String,
        pub supported: Vec<CompiledValue>,
        pub base: HashMap<&'static str, Value>,
    }

    fn text(t: &str) -> Value {
        Value::Str(PyStr::from(t))
    }

    fn input(fields: &Json) -> Value {
        let f = |k: &str| string(get(fields, k));
        Value::Object(Instance::R2SourceInput(Arc::new(R2SourceInput {
            namespace: f("namespace"),
            name: f("name"),
            provider: f("provider"),
            version: f("version"),
            revision: f("revision"),
            registry_namespace: f("registry_namespace"),
            registry_name: f("registry_name"),
            definition: f("definition"),
            token_columns: items(get(fields, "token_columns"))
                .iter()
                .map(string)
                .collect(),
            role: f("role"),
            provider_guarantee: f("provider_guarantee"),
        })))
    }

    impl Run {
        pub fn new(line: &Json) -> Self {
            let supported: Vec<CompiledValue> = (items(get(line, "supported")).iter())
                .map(|item| match item {
                    Json::Int(n) => CompiledValue::Int(n.decimal_unlimited().parse().unwrap()),
                    other => CompiledValue::Str(string(other)),
                })
                .collect();
            let c = |k: &str| text(&string(get(get(line, "compile"), k)));
            let compiled = _query::compile_query(
                &text(&string(get(line, "project"))),
                &c("module"),
                &c("kind"),
                &c("name"),
                &c("dialect"),
                &c("emission_contract"),
                &c("literal_policy"),
                &supported,
            )
            .unwrap();
            let main_emits = match get(line, "main_emits") {
                Json::Bool(b) => Some(*b),
                _ => None,
            };
            assert_eq!(compiled._main_emits, main_emits);
            // The oracle's bundle held the text of the description, which the live compile gives.
            let Template::Live(template) = &compiled._template else {
                panic!("a live template")
            };
            let ArtifactFields::Compiled(artifact) = template.artifact.fields() else {
                panic!("a compiled artifact")
            };
            let root = &artifact.request.verification.completed.root;
            let recorded = encode(
                &unrelied((*root.description).clone()),
                &string(get(line, "producer")),
            )
            .unwrap();
            let recorded = content_pin(&recorded);
            assert_eq!(recorded, string(get(line, "pin")));
            let live = Value::Object(Instance::CompiledQuery(compiled));
            let bundle = _query::export_bundle(&live).unwrap();
            assert_eq!(bundle.compatibility, string(get(line, "compatibility")));
            let loaded = _query::load_bundle(
                &Value::Bytes(bundle.payload.clone()),
                &text(&bundle.pin),
                &text(&bundle.producer),
                &text(&bundle.compatibility),
                &supported,
            )
            .unwrap();
            let a = get(line, "access");
            let f = |k: &str| match get(a, k) {
                Json::Null => Value::None,
                Json::Int(n) => Value::Int(n.clone()),
                v => text(&string(v)),
            };
            let schemas = Value::Tuple(
                items(get(line, "schemas"))
                    .iter()
                    .map(|v| text(&string(v)))
                    .collect(),
            );
            let (access, premise) = if string(get(line, "route")).starts_with("postgres") {
                (
                    Instance::PostgresAccess(Arc::new(PostgresAccess {
                        host: f("host"),
                        port: f("port"),
                        database: f("database"),
                        user: f("user"),
                        password: f("password"),
                        sslmode: f("sslmode"),
                        ca_file: f("ca_file"),
                    })),
                    Instance::PostgresDeploymentPremise(Arc::new(PostgresDeploymentPremise {
                        schemas,
                        verify: pietto_execution::py::Value::Str("trust".into()),
                    })),
                )
            } else {
                (
                    Instance::MySQLAccess(Arc::new(MySQLAccess {
                        host: f("host"),
                        port: f("port"),
                        database: f("database"),
                        user: f("user"),
                        password: f("password"),
                        ca_file: f("ca_file"),
                        account: f("account"),
                        roles: f("roles"),
                    })),
                    Instance::MySQLDeploymentPremise(Arc::new(MySQLDeploymentPremise {
                        schemas,
                        verify: pietto_execution::py::Value::Str("trust".into()),
                    })),
                )
            };
            let t = |k: &str| text(&string(get(line, k)));
            let checkpoint = match get(line, "checkpoint") {
                Json::Null => Value::None,
                v => text(&string(v)),
            };
            let int = |n: i64| Value::Int(pyvalue::PyInt::from(n));
            let base = HashMap::from([
                (
                    "source_requirements",
                    Value::Tuple(items(get(line, "records")).iter().map(input).collect()),
                ),
                ("operation", text(&format!("op-{:032x}", 0xF0000))),
                ("route", t("route")),
                ("access", Value::Object(access)),
                ("premise", Value::Object(premise)),
                (
                    "limits",
                    Value::Object(Instance::ExecutionLimits(Arc::new(
                        ExecutionLimits::default(),
                    ))),
                ),
                ("values", Value::Tuple(vec![int(0), int(1)])),
                ("isolation", text("stable")),
                ("job", Value::None),
                ("parameters", Value::None),
                ("query", live.clone()),
                ("generation", t("generation")),
                ("checkpoint", checkpoint),
                ("expected_pin", text(&bundle.pin)),
                ("accepted_producer", text(&bundle.producer)),
                ("accepted_compatibility", t("compatibility")),
                ("purpose", text("dump recovery")),
                ("seconds", int(120)),
            ]);
            Self {
                live,
                loaded: Value::Object(Instance::CompiledQuery(loaded)),
                identity: string(get(line, "identity")),
                job: t("job"),
                bundle,
                recorded,
                supported,
                base,
            }
        }

        /// The oracle's job held the recorded text; the copy holds the query's bundle.
        pub fn store_bundle(&self, root: &str) {
            let store = rusqlite::Connection::open(format!("{root}/store.sqlite")).unwrap();
            let (new, old) = (&self.bundle, &self.recorded);
            // The job's generation and operations name the bundle too: its pin, producer and size.
            for (table, column) in [("generation", "description"), ("operation", "request")] {
                let update = format!(
                    "UPDATE {table} SET {column} = (SELECT replace(replace(replace({column}, \
                     pin, ?1), producer, ?2), '\"bytes\":' || length(bundle), ?3) FROM job \
                     WHERE pin = ?4) WHERE instr({column}, ?4)"
                );
                let size = format!("\"bytes\":{}", new.payload.len());
                let changed =
                    store.execute(&update, rusqlite::params![new.pin, new.producer, size, old]);
                assert!(changed.unwrap() > 0, "{table}");
            }
            let changed = store.execute(
                "UPDATE job SET bundle = ?, pin = ?, producer = ? WHERE pin = ?",
                rusqlite::params![new.payload, new.pin, new.producer, old],
            );
            assert_eq!(changed.unwrap(), 1);
        }

        fn decoded(&self, v: &Json, root: &str) -> Value {
            let parts = items(v);
            match string(&parts[0]).as_str() {
                "inputs" => Value::Tuple(
                    (items(&parts[1]).iter())
                        .map(|item| {
                            let item = items(item);
                            if string(&item[0]) == "input" {
                                input(&item[1])
                            } else {
                                value(&item[1])
                            }
                        })
                        .collect(),
                ),
                "value" => value(&parts[1]),
                "query" if string(&parts[1]) == "live" => self.live.clone(),
                "query" => self.loaded.clone(),
                "ws" => Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
                    root: root.to_owned(),
                    identity: if string(&parts[1]) == "own" {
                        self.identity.clone()
                    } else {
                        format!("ws-{}", "0".repeat(32))
                    },
                }))),
                _ => value(v),
            }
        }

        /// The step's result as the dump writes it; `None` when it reached the named wait.
        pub fn step(&self, root: &str, kind: &str, changes: &Json) -> Option<Json> {
            let mut a = self.base.clone();
            a.insert(
                "workspace",
                Value::Object(Instance::WorkspaceRef(Arc::new(WorkspaceRef {
                    root: root.to_owned(),
                    identity: self.identity.clone(),
                }))),
            );
            if kind == "recover" {
                a.insert("job", self.job.clone());
            }
            let Json::Object(changes) = changes else {
                panic!("changes {changes:?}")
            };
            for (key, v) in changes {
                let Key::Str(key) = key else {
                    panic!("key {key:?}")
                };
                let key: &'static str = (a.keys().copied())
                    .find(|k| Some(*k) == key.as_str())
                    .unwrap();
                a.insert(key, self.decoded(v, root));
            }
            let g = |k: &str| &a[k];
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if kind == "save" {
                    _r2::save_recoverable(
                        g("workspace"),
                        g("query"),
                        g("source_requirements"),
                        g("operation"),
                        g("route"),
                        g("access"),
                        g("premise"),
                        g("limits"),
                        g("isolation"),
                        g("values"),
                        g("job"),
                        g("parameters"),
                        &self.supported,
                    )
                } else {
                    _r2::recover(
                        g("workspace"),
                        g("job"),
                        g("generation"),
                        g("checkpoint"),
                        g("query"),
                        g("source_requirements"),
                        g("operation"),
                        g("route"),
                        g("access"),
                        g("premise"),
                        g("limits"),
                        g("expected_pin"),
                        g("accepted_producer"),
                        g("accepted_compatibility"),
                        g("purpose"),
                        g("seconds"),
                        g("isolation"),
                        g("values"),
                        g("parameters"),
                        &self.supported,
                    )
                }
            }));
            let got = match got {
                Ok(got) => got,
                Err(panic) => {
                    let message = (panic.downcast_ref::<String>().cloned())
                        .or_else(|| panic.downcast_ref::<&str>().map(|t| (*t).to_owned()))
                        .unwrap_or_default();
                    assert!(
                        message.contains("prepare_refinement_for_binding"),
                        "{message}"
                    );
                    return None;
                }
            };
            Some(match got {
                Err(e) => rejected(&e),
                Ok(r) => Json::Array(vec![
                    s("reply"),
                    s(&r.workspace),
                    r.operation.as_deref().map_or(Json::Null, reply),
                    opt(r.job.as_deref()),
                    opt(r.generation.as_deref()),
                    opt(r.admission.as_deref()),
                    s(&r.terminal),
                    opt(r.settlement.as_deref()),
                    Json::Bool(r.cleanup.is_none()),
                ]),
            })
        }
    }
}

/// SQLite quotes the path that a checked `Float` value fails with. Every other bad path keeps the
/// number of its error.
#[test]
fn a_sqlite_float_check_has_the_word_of_its_cause() {
    for (path, word) in [
        ("Pietto Float overflow", "float_overflow"),
        ("Pietto Float underflow", "float_underflow"),
        ("Pietto Float division by zero", "float_division_by_zero"),
        ("Pietto Float", "SQLITE_ERRORCODE_1"),
    ] {
        let text = format!("bad JSON path: '{path}'");
        let mut error = errors::Raised::new(("sqlite3", "OperationalError"), &text);
        error.sqlite_errorcode = Some(1);
        assert_eq!(errors::native_word(&error).as_deref(), Some(word));
        error.sqlite_errorcode = Some(2);
        let other = errors::native_word(&error);
        assert_eq!(other.as_deref(), Some("SQLITE_ERRORCODE_2"));
    }
}

/// A driver can have read every row when the consumer closes: nothing failed. A run that ends
/// without a failure, an early close or a complete delivery still says that it failed.
#[test]
fn a_run_closed_after_its_last_read_stopped_early() {
    let end = |delivery| {
        let outcome = ("EOF", "ROLLBACK_ACK", delivery, "CLEAN");
        pietto_execution::execution::_handle::_end(true, false, None, None, outcome, false)
    };
    assert_eq!(end("INCOMPLETE"), "STOPPED_EARLY");
    assert_eq!(end("COMPLETE"), "FAILED");
}
