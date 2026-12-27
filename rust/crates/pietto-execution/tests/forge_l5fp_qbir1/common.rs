//! Lane l5fp-qbir1's replay of `tests/test_project_r2_proposal.py`'s public R2 calls.
//!
//! `stage2/prep/l5fp-qbir1/r2_record.py` recorded, per test node and in call order, each
//! `compile_query` (the project's files as the test's world builder wrote them), each
//! `save_recoverable`/`recover` (every argument, the forged `/not-opened` workspace included) and
//! each direct `prepare_live_refinement` of a compiled query, with the 0.2.3 outcome
//! (`tests/fixtures/forge_l5fp_qbir1_r2.jsonl`; the five emission digests of a MySQL `lower` or
//! `upper` are those of the SQL that returns the whole text, and the one of an `Int` division is
//! that of a document that lists PIE-S2106). P02's digest includes the widened signed product
//! for a bound multiplier and the resulting UTF-8 ranges. A replay rebuilds each project,
//! compiles it through this crate and makes the same calls; each port asserts its test's own
//! expectations on them and that every call's outcome is the recorded one.
//! The fixtures' MySQL facts hold the statement's optimizer hint and the one name of equal windows,
//! added by hand.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pietto_exec::_project::project_execution_template::bind_values;
use pietto_exec::_project::project_public_execution::bundle_of;
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, prepare_live_refinement};
use pietto_execution::execution::_access::{
    ExecutionLimits, MySQLAccess, MySQLDeploymentPremise, PostgresAccess, PostgresDeploymentPremise,
};
use pietto_execution::execution::_errors::{RequestRejected, project};
use pietto_execution::execution::_query::{
    CompileQueryError, CompiledQuery, Template, compile_query,
};
use pietto_execution::execution::_r2;
use pietto_execution::execution::_workspace::{WorkspaceRef, new_operation};
use pietto_execution::py::{Instance, Scalar, Value};
use pietto_project_base::_project::project_compiled_schema::Value as CompiledValue;
use pietto_project_core::ports::{Date, Datetime, DecimalValue, PyValue};
use pyvalue::json::{Key, Value as Json};
use pyvalue::{PyInt, PyStr};

/// `(code, detail)` of a `RequestRejected`, `("raised:<type>", str)` of another exception, or
/// `("ok:<type>", None)`.
pub type Outcome = (String, Option<String>);

pub fn get<'a>(value: &'a Json, name: &str) -> &'a Json {
    let Json::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .unwrap_or_else(|| panic!("no {name}"))
        .1
}

pub fn has(value: &Json, name: &str) -> bool {
    matches!(value, Json::Object(pairs) if pairs.iter().any(|(key, _)| *key == Key::Str(PyStr::from(name))))
}

pub fn text(value: &Json) -> String {
    let Json::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn items(value: &Json) -> &[Json] {
    let Json::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

/// Every record of the fixture, grouped by test node, nodes and calls in recorded order.
pub fn nodes(function: &str) -> Vec<(String, Vec<Json>)> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forge_l5fp_qbir1_r2.jsonl");
    let data = std::fs::read_to_string(&path).expect("forge_l5fp_qbir1_r2.jsonl");
    let prefix = format!("tests/test_project_r2_proposal.py::{function}");
    let mut grouped: Vec<(String, Vec<Json>)> = Vec::new();
    for line in data.lines() {
        let record =
            pyvalue::json_read::loads(&PyStr::from(line), &mut Default::default()).expect("JSON");
        let test = text(get(&record, "test"));
        if test != prefix && !test.starts_with(&format!("{prefix}[")) {
            continue;
        }
        match grouped.last_mut() {
            Some((node, calls)) if *node == test => calls.push(record),
            _ => grouped.push((test, vec![record])),
        }
    }
    assert!(!grouped.is_empty(), "{function}: no records");
    grouped
}

/// The `supported_compatibility()` the oracle recorded (pietto-exec's fixture).
pub fn supported() -> &'static Vec<CompiledValue> {
    static SUPPORTED: std::sync::OnceLock<Vec<CompiledValue>> = std::sync::OnceLock::new();
    SUPPORTED.get_or_init(|| {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../pietto-exec/tests/fixtures/compiled_binding.jsonl"
        );
        let data = std::fs::read_to_string(path).expect("compiled_binding.jsonl");
        let first = PyStr::from(data.lines().next().expect("line"));
        let line = pyvalue::json_read::loads(&first, &mut Default::default()).expect("JSON");
        items(get(&line, "compatibility"))
            .iter()
            .map(|item| match item {
                Json::Int(i) => CompiledValue::Int(i.decimal_unlimited().parse().expect("i64")),
                Json::Str(text) => CompiledValue::str(text.as_str().expect("UTF-8")),
                other => panic!("{other:?}"),
            })
            .collect()
    })
}

fn s(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn date(raw: &str) -> Date {
    let parts: Vec<&str> = raw.split('-').collect();
    Date {
        year: parts[0].parse().expect("year"),
        month: parts[1].parse().expect("month"),
        day: parts[2].parse().expect("day"),
    }
}

/// A recorded value as a `PyValue` (a binding's value).
pub fn py_value(value: &Json) -> PyValue {
    match value {
        Json::Null => PyValue::None,
        Json::Str(text) => PyValue::Str(text.clone()),
        tagged => {
            let (tag, raw) = tag_of(tagged);
            let raw_text = || text(raw);
            match tag {
                "bool" => PyValue::Bool(matches!(raw, Json::Bool(true))),
                "int" => {
                    PyValue::Int(PyInt::parse(&PyStr::from(raw_text().as_str())).expect("int"))
                }
                "float" => PyValue::Float(raw_text().parse().expect("float")),
                "decimal" => PyValue::Decimal(DecimalValue::Finite(
                    pyvalue::decimal::PyDecimal::from_literal(&raw_text()).expect("Decimal"),
                )),
                "date" => PyValue::Date(date(&raw_text())),
                "datetime" => {
                    let raw = raw_text();
                    let (day, time) = raw.split_once('T').expect("T");
                    let (time, micro) = time.split_once('.').unwrap_or((time, "0"));
                    let hms: Vec<u32> = time.split(':').map(|p| p.parse().expect("hms")).collect();
                    PyValue::Datetime(Datetime {
                        date: date(day),
                        hour: hms[0],
                        minute: hms[1],
                        second: hms[2],
                        microsecond: micro.parse().expect("microsecond"),
                        utcoffset: None,
                    })
                }
                other => panic!("value tag {other}"),
            }
        }
    }
}

/// The `repr()` of a recorded Decimal, date or datetime.
fn scalar_repr(tag: &str, raw: &str) -> (String, String) {
    match tag {
        "decimal" => ("Decimal".to_owned(), format!("Decimal('{raw}')")),
        "date" => {
            let d = date(raw);
            (
                "date".to_owned(),
                format!("datetime.date({}, {}, {})", d.year, d.month, d.day),
            )
        }
        _ => {
            let (day, time) = raw.split_once('T').expect("T");
            let d = date(day);
            let (time, micro) = time.split_once('.').unwrap_or((time, "0"));
            let mut parts: Vec<u32> = time.split(':').map(|p| p.parse().expect("hms")).collect();
            parts.push(micro.parse().expect("microsecond"));
            while parts.len() > 2 && parts.last() == Some(&0) {
                parts.pop();
            }
            let rest: Vec<String> = parts.iter().map(u32::to_string).collect();
            (
                "datetime".to_owned(),
                format!(
                    "datetime.datetime({}, {}, {}, {})",
                    d.year,
                    d.month,
                    d.day,
                    rest.join(", ")
                ),
            )
        }
    }
}

/// A tagged recorded value's tag and payload (the recorder sorts keys: `fields` sorts before
/// `object`, `origin` before `query`).
fn tag_of(value: &Json) -> (&'static str, &Json) {
    const TAGS: &[&str] = &[
        "object", "query", "bool", "int", "float", "bytes", "tuple", "dict", "decimal", "datetime",
        "date", "other",
    ];
    for tag in TAGS {
        if has(value, tag) {
            return (tag, get(value, tag));
        }
    }
    panic!("untagged: {value:?}")
}

/// Whether a recorded call's `query` is one the test did not compile (a loaded bundle or a
/// forged query).
pub fn foreign_query(record: &Json) -> bool {
    matches!(get(get(record, "args"), "query"), q if has(q, "query") && matches!(get(q, "query"), Json::Null))
}

/// One replayed node: the queries its `compile_query` calls returned, by index.
pub struct Replay {
    pub queries: Vec<Option<Arc<CompiledQuery>>>,
    /// The directory each `compile` wrote its project to, in call order.
    pub roots: Vec<PathBuf>,
}

static UNIQUE: AtomicUsize = AtomicUsize::new(0);

impl Replay {
    pub fn new() -> Self {
        // The oracle venv had every pinned extra installed: the shell's answer is "met".
        let _ = pietto_exec::_project::project_execution::PIN_CHECK.set(|_, _, _| Ok(()));
        Self {
            queries: vec![],
            roots: vec![],
        }
    }

    /// A recorded value as the caller passed it.
    pub fn value(&self, value: &Json) -> Value {
        match value {
            Json::Null => Value::None,
            Json::Str(text) => Value::Str(text.clone()),
            tagged => {
                let (tag, raw) = tag_of(tagged);
                match tag {
                    "bool" => Value::Bool(matches!(raw, Json::Bool(true))),
                    "int" => {
                        Value::Int(PyInt::parse(&PyStr::from(text(raw).as_str())).expect("int"))
                    }
                    "float" => Value::Float(text(raw).parse().expect("float")),
                    "tuple" => Value::Tuple(items(raw).iter().map(|v| self.value(v)).collect()),
                    "dict" => Value::Dict(
                        items(raw)
                            .iter()
                            .map(|pair| (self.value(&items(pair)[0]), self.value(&items(pair)[1])))
                            .collect(),
                    ),
                    tag @ ("decimal" | "date" | "datetime") => {
                        let (type_name, repr) = scalar_repr(tag, &text(raw));
                        Value::Scalar(Scalar {
                            value: py_value(value),
                            type_name,
                            repr,
                        })
                    }
                    "query" => match raw {
                        Json::Int(index) => {
                            let index: usize = index.decimal_unlimited().parse().expect("index");
                            let query = self.queries[index].clone().expect("a compiled query");
                            Value::Object(Instance::CompiledQuery(query))
                        }
                        _ => panic!("a query this replay did not compile: the port builds it"),
                    },
                    "object" => self.object(&text(raw), get(value, "fields")),
                    other => panic!("value tag {other}"),
                }
            }
        }
    }

    fn object(&self, class: &str, fields: &Json) -> Value {
        let f: Vec<Value> = items(fields)
            .iter()
            .map(|pair| self.value(&items(pair)[1]))
            .collect();
        let strings = |at: usize| match &f[at] {
            Value::Str(text) => text.as_str().expect("UTF-8").to_owned(),
            other => panic!("{other:?}"),
        };
        Value::Object(match class {
            "WorkspaceRef" => Instance::WorkspaceRef(Arc::new(WorkspaceRef {
                root: strings(0),
                identity: strings(1),
            })),
            "PostgresAccess" => Instance::PostgresAccess(Arc::new(PostgresAccess {
                host: f[0].clone(),
                port: f[1].clone(),
                database: f[2].clone(),
                user: f[3].clone(),
                password: f[4].clone(),
                sslmode: f[5].clone(),
                ca_file: f[6].clone(),
            })),
            "MySQLAccess" => Instance::MySQLAccess(Arc::new(MySQLAccess {
                host: f[0].clone(),
                port: f[1].clone(),
                database: f[2].clone(),
                user: f[3].clone(),
                password: f[4].clone(),
                ca_file: f[5].clone(),
                account: f[6].clone(),
                roles: f[7].clone(),
            })),
            "PostgresDeploymentPremise" => {
                Instance::PostgresDeploymentPremise(Arc::new(PostgresDeploymentPremise {
                    schemas: f[0].clone(),
                    verify: pietto_execution::py::Value::Str("trust".into()),
                }))
            }
            "MySQLDeploymentPremise" => {
                Instance::MySQLDeploymentPremise(Arc::new(MySQLDeploymentPremise {
                    schemas: f[0].clone(),
                    verify: pietto_execution::py::Value::Str("trust".into()),
                }))
            }
            "ExecutionLimits" => Instance::ExecutionLimits(Arc::new(ExecutionLimits {
                batch_rows: f[0].clone(),
                batch_bytes: f[1].clone(),
                max_rows: f[2].clone(),
                max_bytes: f[3].clone(),
                seconds: f[4].clone(),
                second_run: Value::Bool(true),
            })),
            "R2SourceInput" => Instance::R2SourceInput(Arc::new(r2_input(fields))),
            other => panic!("class {other}"),
        })
    }

    /// `compile_query` of a recorded project, written to a fresh directory.
    pub fn compile(&mut self, record: &Json) -> Result<Arc<CompiledQuery>, CompileQueryError> {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "l5fp-qbir1-r2-{}-{}",
            std::process::id(),
            UNIQUE.fetch_add(1, Ordering::Relaxed)
        ));
        let Json::Object(files) = get(record, "files") else {
            panic!("files")
        };
        for (name, content) in files {
            let Key::Str(name) = name else { panic!("name") };
            let path = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, text(content)).expect("write");
        }
        self.roots.push(root.clone());
        let args = get(record, "args");
        let a = |name: &str| self.value(get(args, name));
        compile_query(
            &s(root.to_str().expect("UTF-8")),
            &a("module"),
            &a("kind"),
            &a("name"),
            &a("dialect"),
            &a("emission_contract"),
            &a("literal_policy"),
            supported(),
        )
    }

    /// `save_recoverable` or `recover` with the recorded arguments, `query` replaced when given.
    pub fn call(&self, record: &Json, query: Option<&Value>) -> Outcome {
        let args = get(record, "args");
        let operation = s(&new_operation());
        let query_value = match query {
            Some(query) => query.clone(),
            None => self.value(get(args, "query")),
        };
        // The trust records are the query's own bundle's (the test reads them from the query), and
        // this build's are not 0.2.3's (R-W9-26, Q17): a recorded record is replaced by the
        // replayed query's, unless the test passed its own all-zero one.
        let root = |name: &str| -> Option<Value> {
            let recorded = self.value(get(args, name));
            if matches!(&recorded, Value::Str(text) if text.as_str().is_some_and(|t| t.chars().all(|c| c == '0')))
            {
                return None;
            }
            let Value::Object(Instance::CompiledQuery(query)) = &query_value else {
                return None;
            };
            let bundle = bundle_of(query.bundled().ok()?)?;
            Some(s(match name {
                "expected_pin" => &bundle.pin,
                "accepted_producer" => &bundle.producer,
                _ => &bundle.compatibility,
            }))
        };
        let a = |name: &str| match name {
            "operation" => operation.clone(),
            "query" => query_value.clone(),
            "expected_pin" | "accepted_producer" | "accepted_compatibility" => {
                root(name).unwrap_or_else(|| self.value(get(args, name)))
            }
            _ => self.value(get(args, name)),
        };
        let result = match text(get(record, "kind")).as_str() {
            "save" => _r2::save_recoverable(
                &a("workspace"),
                &a("query"),
                &a("source_requirements"),
                &a("operation"),
                &a("route"),
                &a("access"),
                &a("premise"),
                &a("limits"),
                &a("isolation"),
                &a("values"),
                &a("job"),
                &a("parameters"),
                supported(),
            ),
            "recover" => _r2::recover(
                &a("workspace"),
                &a("job"),
                &a("generation"),
                &a("checkpoint"),
                &a("query"),
                &a("source_requirements"),
                &a("operation"),
                &a("route"),
                &a("access"),
                &a("premise"),
                &a("limits"),
                &a("expected_pin"),
                &a("accepted_producer"),
                &a("accepted_compatibility"),
                &a("purpose"),
                &a("seconds"),
                &a("isolation"),
                &a("values"),
                &a("parameters"),
                supported(),
            ),
            other => panic!("call {other}"),
        };
        rejected(result)
    }

    /// A direct `prepare_live_refinement(query, bind_values(...), inputs)`.
    pub fn prepare(&self, record: &Json) -> Outcome {
        let index: usize = match get(record, "query") {
            Json::Int(i) => i.decimal_unlimited().parse().expect("index"),
            other => panic!("{other:?}"),
        };
        let query = self.queries[index].clone().expect("compiled");
        let Template::Live(template) = &query._template else {
            panic!("a live template")
        };
        let Json::Object(values) = get(record, "values") else {
            panic!("values")
        };
        let supplied: Vec<_> = (template.slots.iter().cloned())
            .zip(items(&values[0].1).iter().map(py_value))
            .collect();
        let binding = bind_values(template, &supplied, None).expect("bind_values");
        let Json::Object(inputs) = get(record, "inputs") else {
            panic!("inputs")
        };
        let inputs: Vec<R2SourceInput> = items(&inputs[0].1)
            .iter()
            .map(|input| r2_input(get(input, "fields")))
            .collect();
        match prepare_live_refinement(
            &query._origin,
            template,
            query._main_emits,
            &binding,
            &inputs,
        ) {
            Ok(_) => ("ok:LiveR2Preparation".to_owned(), None),
            Err(raised) => (format!("raised:{}", raised.class), Some(raised.message)),
        }
    }

    /// Replays every call of one node; returns each call's (record, actual outcome).
    pub fn run(&mut self, calls: &[Json]) -> Vec<(Json, Outcome)> {
        let mut out = vec![];
        for record in calls {
            let kind = text(get(record, "kind"));
            let actual = match kind.as_str() {
                "compile" => {
                    let query = self
                        .compile(record)
                        .unwrap_or_else(|error| panic!("compile_query refused: {error:?}"));
                    let main_emits = match get(record, "main_emits") {
                        Json::Null => None,
                        Json::Bool(flag) => Some(*flag),
                        other => panic!("{other:?}"),
                    };
                    assert_eq!(query._main_emits, main_emits, "_main_emits");
                    let digest = match get(record, "emission_sha256") {
                        Json::Null => None,
                        value => Some(text(value)),
                    };
                    let actual = (query._emission.as_ref()).map(|bytes| {
                        use sha2::Digest;
                        (sha2::Sha256::digest(bytes).iter())
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>()
                    });
                    assert_eq!(actual, digest, "emission");
                    self.queries.push(Some(query));
                    ("ok:CompiledQuery".to_owned(), None)
                }
                "prepare" => self.prepare(record),
                _ => {
                    if foreign_query(record) {
                        // A query this test did not compile: the port replays it itself.
                        continue;
                    }
                    self.call(record, None)
                }
            };
            out.push((record.clone(), actual));
        }
        out
    }
}

/// `R2SourceInput(*fields)`.
pub fn r2_input(fields: &Json) -> R2SourceInput {
    let f: Vec<&Json> = items(fields).iter().map(|pair| &items(pair)[1]).collect();
    let token_columns = items(get(f[8], "tuple")).iter().map(text).collect();
    R2SourceInput {
        namespace: text(f[0]),
        name: text(f[1]),
        provider: text(f[2]),
        version: text(f[3]),
        revision: text(f[4]),
        registry_namespace: text(f[5]),
        registry_name: text(f[6]),
        definition: text(f[7]),
        token_columns,
        role: text(f[9]),
        provider_guarantee: text(f[10]),
    }
}

/// A call's outcome as the recorder wrote it.
pub fn recorded(record: &Json) -> Outcome {
    let outcome = get(record, "outcome");
    if has(outcome, "rejected") {
        let pair = items(get(outcome, "rejected"));
        let code = text(&pair[0]);
        let detail = match &pair[1] {
            Json::Null => None,
            value => Some(project(&code, &text(value))),
        };
        (code, detail)
    } else if has(outcome, "raised") {
        let pair = items(get(outcome, "raised"));
        (format!("raised:{}", text(&pair[0])), Some(text(&pair[1])))
    } else {
        (format!("ok:{}", text(get(outcome, "ok"))), None)
    }
}

pub fn rejected<T>(result: Result<T, RequestRejected>) -> Outcome {
    match result {
        Ok(_) => ("ok:SaveReply".to_owned(), None),
        Err(error) => (error.failure.code.clone(), error.failure.detail.clone()),
    }
}

/// `("PIE-R1004", <the public word of an owner's label>)`.
pub fn r1004(label: &str) -> Outcome {
    ("PIE-R1004".to_owned(), Some(project("PIE-R1004", label)))
}

pub fn unqualified() -> Outcome {
    r1004("PUBLIC_R2_UNQUALIFIED_FORM")
}

pub fn workspace() -> Outcome {
    (
        "PIE-R1009".to_owned(),
        Some("internal_workspace_parent".to_owned()),
    )
}

/// One replayed node: its id, its R2 calls' (kind, outcome) in order, and its queries.
pub type Node = (String, Vec<(String, Outcome)>, Replay);

/// Replays every node of `function` and asserts each call's outcome is the recorded one; returns
/// the R2 outcomes (`save`/`recover`/`prepare`) of each node, in call order.
pub fn replay(function: &str) -> Vec<Node> {
    nodes(function)
        .into_iter()
        .map(|(node, calls)| {
            let mut replay = Replay::new();
            let results = replay.run(&calls);
            let mut outcomes = vec![];
            for (record, actual) in results {
                let kind = text(get(&record, "kind"));
                if kind == "compile" {
                    continue;
                }
                assert_eq!(
                    actual,
                    recorded(&record),
                    "{node}: call {:?}",
                    get(&record, "call")
                );
                outcomes.push((kind, actual));
            }
            (node, outcomes, replay)
        })
        .collect()
}

/// The node's parameter id (`[<id>]`).
pub fn param(node: &str) -> &str {
    node.split_once('[')
        .map_or("", |(_, rest)| rest.trim_end_matches(']'))
}
