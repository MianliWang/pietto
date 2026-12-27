//! `project_refinement_enumeration` against the oracle: every VERIFIED emission (PRESERVE) of
//! every corpus PostgreSQL/MySQL project (copied in-crate from `baseline/corpus/inputs/project`),
//! per token variant the retained requirements and `prepare_refinement`, `refinement_state`'s
//! verdict, then per route of the family the honest observed source admission and `Enumeration`
//! scenarios (operations with their outcome and the progress after each),
//! `prepare_refined_execution` and `attempt_clock` over scripted replies. The oracle facts are
//! `tools/exec2/dump_enumeration.py` (191f0eed); `PIETTO_ENUMERATION=<file>` reads another dump.
//! The fixtures' MySQL facts hold the statement's optimizer hint, and the `batch_bytes` facts
//! `REFINEMENT_BATCH_LIMIT`, added by hand.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; the test is single-threaded

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
use pietto_exec::_project::project_execution::{
    ExecutionLimits, ExecutionRequest, MySQLAccess, PostgresAccess,
};
use pietto_exec::_project::project_execution_reader::{
    AdbcColumnMeta, MySQLColumnMeta, NativeMeta, PgColumnMeta,
};
use pietto_exec::_project::project_execution_source::{
    ObservedSource, TokenType, admit_observed_sources,
};
use pietto_exec::_project::project_public_r2_proposal::{R2SourceInput, retained_requirements};
use pietto_exec::_project::project_refinement::{RefinedQuery, TieRefinement, prepare_refinement};
use pietto_exec::_project::project_refinement_enumeration::{
    CheckedPage, Enumeration, PageRequest, RefinedExecutionRequest, attempt_clock,
    prepare_refined_execution, refinement_state, verify_refined_execution,
};
use pietto_exec::py::{
    EmissionArtifactOrCompiledEmissionArtifact as Artifact, PostgresAccessOrMySQLAccess as Access,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_arrow_result::Value as Native;
use pietto_results::_project::project_result_output::prepare_output;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

const TOKENS: [&[&str]; 2] = [&["tok"], &["t1", "t2"]];
const CLOCK: &str = "2026-11-13 10:00:00.000000";

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

fn pairs(value: &Value) -> &[(Key, Value)] {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn int(value: &Value) -> i64 {
    let Value::Int(n) = value else {
        panic!("not an int: {value:?}")
    };
    n.decimal_unlimited().parse().expect("i64")
}

fn opt_int(value: &Value) -> Option<i64> {
    (!matches!(value, Value::Null)).then(|| int(value))
}

fn opt_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

fn text(value: &str) -> Value {
    Value::Str(PyStr::from(value))
}

fn num(value: i64) -> Value {
    Value::Int(PyInt::from(value))
}

fn arr(values: Vec<Value>) -> Value {
    Value::Array(values)
}

fn raised(stage: &str, error: &Raised) -> Value {
    arr(vec![text(stage), text(error.class), text(&error.message)])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn iso_date(d: &Date) -> String {
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

fn iso_datetime(d: &Datetime) -> String {
    let mut out = format!(
        "{}T{:02}:{:02}:{:02}",
        iso_date(&d.date),
        d.hour,
        d.minute,
        d.second
    );
    if d.microsecond != 0 {
        out.push_str(&format!(".{:06}", d.microsecond));
    }
    assert!(d.utcoffset.is_none(), "naive datetimes only");
    out
}

fn decimal_text(d: &DecimalValue) -> String {
    match d {
        DecimalValue::Finite(d) => d.to_sci_string(),
        other => panic!("non-finite Decimal {other:?}"),
    }
}

fn parse_decimal(text: &str) -> DecimalValue {
    match pyvalue::decimal::DecimalValue::parse(&PyStr::from(text)).expect("Decimal") {
        pyvalue::decimal::DecimalValue::Finite(d) => DecimalValue::Finite(d),
        _ => panic!("finite Decimal"),
    }
}

/// `encv` of a native value.
fn enc_native(v: &Native) -> Value {
    match v {
        Native::None => arr(vec![text("n")]),
        Native::Bool(b) => arr(vec![text("t"), Value::Bool(*b)]),
        Native::Int(n) => arr(vec![text("i"), text(&n.decimal_unlimited())]),
        Native::Str(t) => arr(vec![text("s"), Value::Str(t.clone())]),
        Native::Bytes(b) => arr(vec![text("b"), text(&hex(b))]),
        Native::Decimal(d) => arr(vec![text("d"), text(&decimal_text(d))]),
        Native::Float(x) => arr(vec![text("f"), text(&pyvalue::float::hex(*x))]),
        Native::Datetime { value, .. } => arr(vec![text("ts"), text(&iso_datetime(value))]),
        Native::Date(d) => arr(vec![text("date"), text(&iso_date(d))]),
        Native::Uuid(u) => arr(vec![text("u"), text(&format!("{u:032x}"))]),
        other => arr(vec![text("?"), text(&format!("{other:?}"))]),
    }
}

/// `encv` of a coordinate value.
fn enc_py(v: &PyValue) -> Value {
    match v {
        PyValue::None => arr(vec![text("n")]),
        PyValue::Bool(b) => arr(vec![text("t"), Value::Bool(*b)]),
        PyValue::Int(n) => arr(vec![text("i"), text(&n.decimal_unlimited())]),
        PyValue::Str(t) => arr(vec![text("s"), Value::Str(t.clone())]),
        PyValue::Decimal(d) => arr(vec![text("d"), text(&decimal_text(d))]),
        other => arr(vec![text("?"), text(&format!("{other:?}"))]),
    }
}

/// `decv`.
fn dec(item: &Value) -> Native {
    let item = items(item);
    let tag = s(&item[0]);
    let v = || s(&item[1]);
    match tag.as_str() {
        "n" => Native::None,
        "t" => Native::Bool(opt_bool(&item[1]).expect("bool")),
        "s" => Native::Str(match &item[1] {
            Value::Str(t) => t.clone(),
            other => panic!("str {other:?}"),
        }),
        "i" => Native::Int(PyInt::parse(&PyStr::from(v().as_str())).expect("int")),
        "b" => Native::Bytes(unhex(&v())),
        "d" => Native::Decimal(parse_decimal(&v())),
        "f" => Native::Float(pyvalue::float::fromhex(&PyStr::from(v().as_str())).expect("float")),
        "date" => {
            let t = v();
            Native::Date(Date {
                year: t[0..4].parse().expect("year"),
                month: t[5..7].parse().expect("month"),
                day: t[8..10].parse().expect("day"),
            })
        }
        "ts" => {
            let t = v();
            Native::Datetime {
                value: Datetime {
                    date: Date {
                        year: t[0..4].parse().expect("year"),
                        month: t[5..7].parse().expect("month"),
                        day: t[8..10].parse().expect("day"),
                    },
                    hour: t[11..13].parse().expect("hour"),
                    minute: t[14..16].parse().expect("minute"),
                    second: t[17..19].parse().expect("second"),
                    microsecond: if t.len() > 19 {
                        t[20..].parse().expect("us")
                    } else {
                        0
                    },
                    utcoffset: None,
                },
                fold: 0,
            }
        }
        _ => Native::Uuid(u128::from_str_radix(&v(), 16).expect("uuid")),
    }
}

/// `decv` of an environment value.
fn dec_py(item: &Value) -> PyValue {
    match dec(item) {
        Native::None => PyValue::None,
        Native::Bool(b) => PyValue::Bool(b),
        Native::Int(n) => PyValue::Int(n),
        Native::Str(t) => PyValue::Str(t),
        other => panic!("environment value {other:?}"),
    }
}

fn meta(item: &Value) -> NativeMeta {
    let item = items(item);
    match s(&item[0]).as_str() {
        "pg" => NativeMeta::Postgres(PgColumnMeta {
            name: s(&item[1]),
            type_code: int(&item[2]),
            null_ok: opt_bool(&item[3]),
            precision: opt_int(&item[4]),
            scale: opt_int(&item[5]),
            display_size: None,
            internal_size: None,
        }),
        "my" => NativeMeta::MySQL(MySQLColumnMeta {
            name: s(&item[1]),
            type_code: int(&item[2]),
            null_ok: opt_int(&item[3]),
            flags: int(&item[4]),
            column_length: 0,
            decimals: 0,
            charset: int(&item[5]),
        }),
        _ => NativeMeta::Adbc(AdbcColumnMeta {
            ordinal: int(&item[1]),
            name: s(&item[2]),
            r#type: s(&item[3]),
            metadata: crate::adbc_metadata(
                &s(&item[3]),
                (items(&item[5]).iter())
                    .map(|p| (s(&items(p)[0]), s(&items(p)[1])))
                    .collect(),
            ),
            nullable: opt_bool(&item[4]),
        }),
    }
}

/// Python `repr` of a native argument.
fn repr(value: &PyValue) -> String {
    match value {
        PyValue::None => "None".to_owned(),
        PyValue::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        PyValue::Int(i) => i.decimal_unlimited(),
        PyValue::Float(f) => pyvalue::float::repr(*f),
        PyValue::Str(text) => pyvalue::repr::repr_str(text),
        PyValue::Decimal(d) => format!("Decimal('{}')", decimal_text(d)),
        other => format!("{other:?}"),
    }
}

fn declaration(
    source: &pietto_emit::_project::project_sql_emission_contract::BoundSource,
    tokens: &[&str],
) -> R2SourceInput {
    R2SourceInput {
        namespace: source.namespace.clone(),
        name: source.name.clone(),
        provider: "pietto-test".into(),
        version: "1".into(),
        revision: "r1".into(),
        registry_namespace: "registry".into(),
        registry_name: "tokens".into(),
        definition: "SELECT 1".into(),
        token_columns: tokens.iter().map(|t| (*t).to_owned()).collect(),
        role: "primary".into(),
        provider_guarantee: "exact".into(),
    }
}

fn access(family: &str) -> Access {
    if family == "postgres" {
        return Access::PostgresAccess(Arc::new(PostgresAccess {
            host: "127.0.0.1".into(),
            port: 5432,
            database: "d".into(),
            user: "u".into(),
            password: "p".into(),
            sslmode: "disable".into(),
            ca_file: None,
        }));
    }
    Access::MySQLAccess(Arc::new(MySQLAccess {
        host: "127.0.0.1".into(),
        port: 3306,
        database: "d".into(),
        user: "u".into(),
        password: "p".into(),
        ca_file: "/ca.pem".into(),
        account: "u@%".into(),
        roles: "NONE".into(),
        verify_identity: true,
        loopback_tls_exception: false,
        transaction_observation: "performance_schema_own_transaction".into(),
    }))
}

/// `dump_enumeration.admissions`: the honest observation of each source on `route`.
fn observations(query: &RefinedQuery, route: &str, observed: &Value) -> Vec<Arc<ObservedSource>> {
    (query.sources.iter().zip(items(observed)))
        .map(|(req, o)| {
            let token = |t: &Value| match t {
                Value::Int(n) => TokenType::Postgres(n.decimal_unlimited().parse().expect("oid")),
                Value::Str(t) => TokenType::Adbc(t.as_str().expect("UTF-8").to_owned()),
                pair => TokenType::MySQL(int(&items(pair)[0]), int(&items(pair)[1])),
            };
            Arc::new(ObservedSource {
                requirement: req.clone(),
                route: route.to_owned(),
                session_id: 7,
                role: req.role.clone(),
                registry: vec![vec![
                    PyValue::Str(PyStr::from(req.provider.as_str())),
                    PyValue::Str(PyStr::from(req.version.as_str())),
                    PyValue::Int(PyInt::from(1)),
                    PyValue::Str(PyStr::from(req.revision.as_str())),
                ]],
                definition: req.definition.clone(),
                token_types: items(get(o, "token_types")).iter().map(token).collect(),
                collision_rows: Vec::new(),
                schema: items(get(o, "schema")).iter().map(meta).collect(),
                collations: (items(get(o, "collations")).iter())
                    .map(|c| (s(&items(c)[0]), s(&items(c)[1])))
                    .collect(),
                terminals: items(get(o, "terminals")).iter().map(s).collect(),
            })
        })
        .collect()
}

fn limits(value: &Value) -> ExecutionLimits {
    let v = items(value);
    ExecutionLimits {
        batch_rows: int(&v[0]),
        batch_bytes: int(&v[1]),
        max_rows: int(&v[2]),
        max_bytes: int(&v[3]),
        seconds: match &v[4] {
            Value::Float(x) => *x,
            other => int(other) as f64,
        },
        second_run: true,
    }
}

/// Python's `stream.<method>` on a failed `new` (stream None).
fn live<'a>(stream: &'a Option<Enumeration>, method: &str) -> Result<&'a Enumeration, Raised> {
    stream.as_ref().ok_or_else(|| {
        Raised::new(
            "AttributeError",
            &format!("'NoneType' object has no attribute '{method}'"),
        )
    })
}

fn index_error() -> Raised {
    Raised::new("IndexError", "list index out of range")
}

/// `dump_enumeration.run`: one scenario's outcomes and progress.
fn run(query: &Arc<RefinedQuery>, route: &str, observed: &Value, ops: &[Value]) -> Vec<Value> {
    let mut results = Vec::new();
    let mut stream: Option<Enumeration> = None;
    let mut pages: Vec<Arc<PageRequest>> = Vec::new();
    let mut checked: Vec<Arc<CheckedPage>> = Vec::new();
    for op in ops {
        let kind = s(get(op, "op"));
        let outcome: Result<Value, Raised> = (|| match kind.as_str() {
            "new" => {
                let reads = pietto_results::_project::project_result_output::source_read_columns(
                    &query.output,
                )
                .expect("reads");
                let route_of = (pairs(op).iter())
                    .find(|(k, _)| *k == Key::Str(PyStr::from("route")))
                    .map_or_else(|| route.to_owned(), |(_, v)| s(v));
                let admission = admit_observed_sources(
                    &query.sources,
                    &reads,
                    &observations(query, route, observed),
                    &route_of,
                    7,
                    "primary",
                    items(get(op, "env")).iter().map(dec_py).collect(),
                )?;
                let clock = opt_bool(get(op, "clock"))
                    .expect("clock")
                    .then(|| CLOCK.to_owned());
                stream = Some(Enumeration::new(
                    query.clone(),
                    admission,
                    Arc::new(limits(get(op, "limits"))),
                    None,
                    clock,
                    None,
                    None,
                )?);
                Ok(arr(vec![text("ok")]))
            }
            "request" => {
                let p = live(&stream, "request_page")?.request_page(None, None)?;
                pages.push(p.clone());
                let sql = std::str::from_utf8(&p.native.sql).expect("UTF-8");
                let sql = crate::recorded_orders::plain(sql);
                Ok(arr(vec![
                    text("page"),
                    num(p.ordinal),
                    text(&format!(
                        "sha256:{}",
                        pyvalue::hashlib::sha256_hexdigest(sql.as_bytes())
                    )),
                    arr(p.native.arguments.iter().map(|a| text(&repr(a))).collect()),
                    num(p.native.uses.len() as i64),
                    p.frontier
                        .as_ref()
                        .map_or(Value::Null, |f| arr(f.iter().map(enc_py).collect())),
                ]))
            }
            "check" => {
                let p = if s(get(op, "page")) == "last" {
                    pages.last()
                } else {
                    pages.first()
                }
                .ok_or_else(index_error)?
                .clone();
                let enumeration = live(&stream, "check_page")?;
                let metadata: Vec<NativeMeta> = items(get(op, "meta")).iter().map(meta).collect();
                let rows: Vec<Vec<Native>> = (items(get(op, "rows")).iter())
                    .map(|row| items(row).iter().map(dec).collect())
                    .collect();
                let c = enumeration.check_page(
                    &p,
                    &metadata,
                    &rows,
                    &s(get(op, "terminal")),
                    None,
                    None,
                )?;
                checked.push(c.clone());
                Ok(arr(vec![
                    text("checked"),
                    arr((c.rows.iter())
                        .map(|row| arr(row.iter().map(enc_native).collect()))
                        .collect()),
                    arr((c.coordinates.iter())
                        .map(|key| arr(key.iter().map(enc_py).collect()))
                        .collect()),
                    num(c.raw_bytes),
                    Value::Bool(c.complete),
                ]))
            }
            "commit" => {
                let cancel = AtomicBool::new(true);
                let cancel = opt_bool(get(op, "cancel"))
                    .expect("cancel")
                    .then_some(&cancel);
                let deadline = (opt_bool(get(op, "deadline")).expect("deadline"))
                    .then(|| Instant::now() - Duration::from_secs(1));
                let enumeration = live(&stream, "commit_page")?;
                let last = checked.last().ok_or_else(index_error)?.clone();
                enumeration.commit_page(&last, cancel, deadline, None, None)?;
                Ok(arr(vec![text("ok")]))
            }
            _ => {
                live(&stream, "verify")?.verify(None, None)?;
                Ok(arr(vec![text("ok")]))
            }
        })();
        let outcome =
            outcome.unwrap_or_else(|e| arr(vec![text("error"), text(e.class), text(&e.message)]));
        let progress = stream.as_ref().map_or(Value::Null, |e| {
            let (rows, pages, complete, failed) = e.progress();
            arr(vec![
                num(rows),
                num(pages),
                Value::Bool(complete),
                Value::Bool(failed),
            ])
        });
        results.push(arr(vec![outcome, progress]));
    }
    results
}

/// `dump_enumeration.refined_facts`.
fn refined(query: &Arc<RefinedQuery>, family: &str, route: &str) -> Vec<Value> {
    let mut facts = Vec::new();
    match prepare_refined_execution(
        query,
        access(family),
        Arc::new(ExecutionLimits::default()),
        "stable",
        None,
        route,
        None,
    ) {
        Ok(request) => {
            facts.push(arr(vec![text("ok")]));
            for clock in [CLOCK, "2026-13-01 00:00:00.000000"] {
                let changed = RefinedExecutionRequest {
                    execution: request.execution.clone(),
                    refinement: request.refinement.clone(),
                    live_r2: None,
                    clock: Some(clock.to_owned()),
                    proven: Default::default(),
                };
                facts.push(match verify_refined_execution(&changed, None) {
                    Ok(()) => arr(vec![text("ok")]),
                    Err(e) => raised("verify", &e),
                });
            }
        }
        Err(e) => facts.push(raised("prepare", &e)),
    }
    let request = |clock: Option<&str>| RefinedExecutionRequest {
        proven: Default::default(),
        execution: Arc::new(ExecutionRequest {
            artifact: query.original.clone(),
            contract: Some(query.output.contract.clone()),
            access: access(family),
            limits: Arc::new(ExecutionLimits::default()),
            isolation: "stable".into(),
            source_requirement: None,
            binding: None,
            projection: None,
            output: Some(query.output.clone()),
            mysql_deployment: None,
            route: route.into(),
            postgres_adbc_deployment: None,
            postgres_deployment: None,
            proven: Default::default(),
        }),
        refinement: query.clone(),
        live_r2: None,
        clock: clock.map(str::to_owned),
    };
    let clock = || Native::Str(PyStr::from(CLOCK));
    let replies: [Vec<Vec<Native>>; 6] = [
        vec![vec![clock()]],
        vec![vec![clock(), clock()]],
        vec![],
        vec![vec![Native::Str(PyStr::from("x"))]],
        vec![vec![Native::Int(PyInt::from(7))]],
        vec![vec![clock()], vec![clock()]],
    ];
    let plain = request(None);
    for reply in replies {
        facts.push(match attempt_clock::<Raised>(&plain, |_| Ok(reply)) {
            Ok(found) => arr(vec![text("clock"), found.map_or(Value::Null, |t| text(&t))]),
            Err(e) => raised("clock", &e),
        });
    }
    let recorded = request(Some("2026-01-01 00:00:00.000000"));
    let found = attempt_clock::<Raised>(&recorded, |_| panic!("no read")).expect("recorded");
    facts.push(arr(vec![
        text("recorded"),
        found.map_or(Value::Null, |t| text(&t)),
    ]));
    facts
}

/// One token variant's fact, compared part by part (failures named by `at`).
fn compare_fact(
    artifact: &Artifact,
    output: &Arc<pietto_results::_project::project_result_output::GeneralOutput>,
    tokens: &[&str],
    want: &Value,
    at: &str,
    counts: &mut (usize, usize),
    failures: &mut Vec<String>,
) {
    let mut check = |name: String, got: &Value, expected: &Value| {
        counts.0 += 1;
        if got != expected {
            failures.push(format!("{at} {name}:\n  {got:?}\n  {expected:?}"));
        }
    };
    let family = artifact.fields().family().to_owned();
    let inputs: Vec<R2SourceInput> = (artifact.fields().sources().iter())
        .map(|s| declaration(s, tokens))
        .collect();
    let prepared = retained_requirements(artifact, &inputs).and_then(|sources| {
        prepare_refinement(
            artifact,
            &sources,
            &Arc::new(TieRefinement::default()),
            Some(output.clone()),
            None,
        )
    });
    let want = items(want);
    let query = match prepared {
        Err(e) => {
            check(
                "prepare".into(),
                &arr(vec![raised("prepare", &e)]),
                &arr(want.to_vec()),
            );
            return;
        }
        Ok(query) => query,
    };
    if want[0] != text("ok") {
        check("prepare".into(), &text("ok"), &arr(want.to_vec()));
        return;
    }
    let state = match refinement_state(&query) {
        Ok(_) => arr(vec![text("ok")]),
        Err(e) => raised("state", &e),
    };
    check("state".into(), &state, &want[1]);
    let mut scenarios = 0;
    for (route, facts) in pairs(&want[2]) {
        let Key::Str(route) = route else {
            panic!("route")
        };
        let route = route.as_str().expect("UTF-8");
        let observed = get(facts, "observations");
        check(
            format!("{route} refined"),
            &arr(refined(&query, &family, route)),
            get(facts, "refined"),
        );
        for (name, scenario) in pairs(get(facts, "scenarios")) {
            let Key::Str(name) = name else {
                panic!("scenario")
            };
            scenarios += 1;
            let got = run(&query, route, observed, items(get(scenario, "ops")));
            let wants = items(get(scenario, "results"));
            for (i, (g, w)) in got.iter().zip(wants).enumerate() {
                check(
                    format!("{route} {} op {i}", name.as_str().expect("UTF-8")),
                    g,
                    w,
                );
            }
        }
    }
    counts.1 += scenarios;
}

#[test]
fn enumeration_matches_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus = crate::recorded_orders::tree(&manifest.join("tests/fixtures/corpus/project"));
    let path = std::env::var("PIETTO_ENUMERATION").map_or_else(
        |_| manifest.join("tests/fixtures/enumeration.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut counts = (0, 0);
    let mut failures = Vec::new();
    for line in data.lines().filter(|l| !l.is_empty()) {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let family = project.rsplit('/').next().expect("family").to_owned();
        let Ok(context) =
            _prepare_emission_context(&corpus.join(&project), &"contract.json".into())
        else {
            panic!("{project}: no emission context")
        };
        for want in items(get(&record, "artifacts")) {
            let owner = usize::try_from(int(get(want, "owner"))).expect("owner");
            let Outcome::EmissionOutcome(outcome) = _emit_owner(
                &context,
                &context.owners[owner],
                &family,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                false,
            ) else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = Artifact::EmissionArtifact(outcome.artifact.clone().expect("verified"));
            let output = prepare_output(&artifact.held(), None).expect("output");
            for (tokens, fact) in TOKENS.iter().zip(items(get(want, "facts"))) {
                let at = format!("{project} owner {owner} {tokens:?}");
                compare_fact(
                    &artifact,
                    &output,
                    tokens,
                    fact,
                    &at,
                    &mut counts,
                    &mut failures,
                );
            }
        }
    }
    let shown: Vec<&String> = failures.iter().take(12).collect();
    assert!(
        failures.is_empty(),
        "{} of {} facts differ:\n{}",
        failures.len(),
        counts.0,
        shown
            .iter()
            .map(|f| f.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    println!(
        "enumeration oracle: {}/{} facts equal ({} scenarios)",
        counts.0, counts.0, counts.1
    );
}
