//! Differential test of `emit_compiled` (py `project_compiled_lowering.py:60`) against the oracle
//! dump (`tools/compiled/dump_lowering.py`): each golden payload emitted with its slot values as
//! `prepare_compiled_template` passes them. A cell compares the outcome, and for `ok` the SQL
//! bytes, the fixed-value count and the native parameter uses. `PIETTO_COMPILED_LOWERING=<file>`
//! runs a fuller dump. A cell that reaches a named `todo!()` (a path or upstream function not
//! ported yet) is counted as pending under its message. A line with `inspection` also compares
//! the compiled branch of `inspect_project_sql_emission` (exec's template preparation runs it).
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.

use std::collections::BTreeMap;
use std::sync::Arc;

use pietto_compiled::_project::project_compiled_lowering::emit_compiled;
use pietto_compiled::ports::CompiledEmissionCheckImpl;
use pietto_emit::_project::project_sql_emission::CompiledEmissionArtifactBase;
use pietto_emit::_project::project_sql_emission_ast::RowColumn;
use pietto_emit::_project::project_sql_emission_inspection::{
    InspectionArtifact, InspectionColumn, InspectionRequest, inspect_project_sql_emission,
};
use pietto_emit::_project::project_sql_emission_joins::JoinOutput;
use pietto_emit::py::{ResultColumnOrResultGroupColumn as RC, SQLColumnOrSQLLiteralColumn as C};
use pietto_project_base::_project::project_compiled_schema::{
    Address, Description, ScalarValue, SchemaError, Value, content_pin, decode, encode,
};
use pietto_project_core::_project::model::CompiledProjectInput;
use pietto_project_core::ports::{DescriptionCheck, PyValue};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value as Json};
use pyvalue::json_read::{Hooks, loads};

/// The oracle's loader verified each payload; the description check is not under test here.
struct Accepted;
impl DescriptionCheck for Accepted {
    fn verify_description(&self, _: &Description) -> Result<(), SchemaError> {
        Ok(())
    }
}

fn get<'a>(line: &'a Json, key: &str) -> Option<&'a Json> {
    let Json::Object(pairs) = line else {
        panic!("object")
    };
    (pairs.iter())
        .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v)
}

fn text(json: &Json) -> String {
    match json {
        Json::Str(s) => s.as_str().expect("utf-8").to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn int(json: &Json) -> i64 {
    match json {
        Json::Int(i) => i.decimal_unlimited().parse().expect("i64"),
        other => panic!("not int: {other:?}"),
    }
}

fn rendered(error: &SchemaError) -> String {
    match error {
        SchemaError::Compiled(e) => format!("CompiledError:{}", e.0),
        SchemaError::Python(name) | SchemaError::Raised(name, _) => (*name).to_owned(),
    }
}

/// `root.records[record.get("literal")].get("value").value` of each slot record.
fn slot_values(description: &Description) -> Vec<PyValue> {
    let records: std::collections::HashMap<&Address, _> =
        description.records().map(|r| (&r.address, r)).collect();
    (description.records())
        .filter(|r| r.address.kind == "slot")
        .map(|r| {
            let literal = records[r
                .get("literal")
                .expect("literal")
                .address()
                .expect("address")];
            match literal.get("value").expect("value") {
                Value::Scalar(s) => match &s.value {
                    ScalarValue::Bool(b) => PyValue::Bool(*b),
                    ScalarValue::Int(i) => PyValue::Int(pyvalue::PyInt::from(*i)),
                    ScalarValue::Float(f) => PyValue::Float(*f),
                    ScalarValue::Str(s) => PyValue::Str(PyStr::from(s.as_str())),
                },
                other => panic!("slot literal value {other:?}"),
            }
        })
        .collect()
}

std::thread_local! {
    /// Where the last panic of this thread happened (`file:line`).
    static AT: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

enum Cell {
    Equal,
    Differ(String),
    Pending(String),
}

fn cell(line: &Json) -> Cell {
    let raw = text(get(line, "payload").expect("payload"));
    let description = decode(raw.as_bytes()).expect("golden payload decodes");
    let pin = content_pin(&encode(&description).expect("encode")).expect("pin");
    let values = slot_values(&description);
    let (producer, compatibility) = (
        description.producer.clone(),
        description.compatibility.clone(),
    );
    let root = Arc::new(
        CompiledProjectInput::new(
            Arc::new(description),
            pin,
            producer,
            compatibility,
            Arc::new(Accepted),
        )
        .expect("root"),
    );
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        emit_compiled(&root, &values, None, &pietto_compiled::ports::NoExec)
            .map(|(artifact, _)| artifact)
    }));
    let outcome = text(get(line, "outcome").expect("outcome"));
    let result = match result {
        Ok(result) => result,
        Err(payload) => {
            let message = (payload.downcast_ref::<String>().cloned())
                .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            let at = AT.with(|at| at.borrow().clone());
            let message: String = message.chars().take(90).collect();
            return Cell::Pending(format!("{message} @ {at}"));
        }
    };
    let artifact = match (result, outcome.as_str()) {
        (Ok(artifact), "ok") => artifact,
        (Ok(_), want) => return Cell::Differ(format!("ok != {want}")),
        (Err(error), want) if rendered(&error) == want => return Cell::Equal,
        (Err(error), want) => return Cell::Differ(format!("{} != {want}", rendered(&error))),
    };
    let want_sql = text(get(line, "sql").expect("sql"));
    let sql = String::from_utf8_lossy(&artifact.rendered.sql).into_owned();
    if sql != want_sql {
        return Cell::Differ(format!("sql\n  rust:   {sql}\n  oracle: {want_sql}"));
    }
    let original = int(get(line, "original").expect("original"));
    let generated = int(get(line, "generated").expect("generated"));
    let counts = (
        artifact.original_requirements.len() as i64,
        artifact.generated_requirements.len() as i64,
    );
    if counts != (original, generated) {
        return Cell::Differ(format!(
            "requirements {counts:?} != {:?}",
            (original, generated)
        ));
    }
    let fixed = int(get(line, "fixed").expect("fixed"));
    if artifact.fixed_values.len() as i64 != fixed {
        return Cell::Differ(format!("fixed {} != {fixed}", artifact.fixed_values.len()));
    }
    let Some(Json::Array(uses)) = get(line, "uses") else {
        panic!("uses")
    };
    let want: Vec<(i64, i64, String)> = (uses.iter())
        .map(|u| {
            let Json::Array(u) = u else { panic!("use") };
            (int(&u[0]), int(&u[1]), text(&u[2]))
        })
        .collect();
    let mine: Vec<(i64, i64, String)> = (artifact.parameter_uses.iter())
        .map(|u| (u.ordinal, u.server_index, u.physical_type.clone()))
        .collect();
    if mine != want {
        return Cell::Differ(format!("uses {mine:?} != {want:?}"));
    }
    match get(line, "inspection") {
        Some(want) => match inspection(&artifact) {
            Ok(found) if found == *want => Cell::Equal,
            Ok(found) => Cell::Differ(format!(
                "inspection\n  rust:   {found:?}\n  oracle: {want:?}"
            )),
            Err(message) => Cell::Differ(format!("inspection refused: {message}")),
        },
        None => Cell::Equal,
    }
}

/// `inspect_project_sql_emission(artifact, artifact.request)` as `dump_lowering.py` records it:
/// the range count and FNV-1a 64 digest, the column types and the parameter-token positions.
fn inspection(artifact: &Arc<CompiledEmissionArtifactBase>) -> Result<Json, String> {
    let view = inspect_project_sql_emission(
        &InspectionArtifact::Compiled(artifact.clone()),
        &InspectionRequest::Compiled(artifact.request.clone()),
        &CompiledEmissionCheckImpl,
    )?;
    let ranges: String = (view.ranges.iter())
        .map(|r| {
            let counts: Vec<String> = r.origins.iter().map(|(_, a)| a.len().to_string()).collect();
            format!(
                "{}|{}|{}|{}|{}\n",
                r.kind,
                r.role,
                r.start,
                r.end,
                counts.join(",")
            )
        })
        .collect();
    let mut digest: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in ranges.bytes() {
        digest = (digest ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    }
    let int = |i: i64| Json::Int(pyvalue::PyInt::from(i));
    let string = |t: &str| Json::Str(PyStr::from(t));
    Ok(Json::Array(vec![
        int(view.ranges.len() as i64),
        string(&format!("{digest:016x}")),
        Json::Array(view.columns.iter().map(|c| string(type_name(c))).collect()),
        Json::Array(
            (view.parameter_uses.iter())
                .map(|(_, r)| int(r.position))
                .collect(),
        ),
    ]))
}

/// `type(column).__name__`.
fn type_name(column: &InspectionColumn) -> &'static str {
    match column {
        InspectionColumn::Select(C::SQLColumn(_)) => "SQLColumn",
        InspectionColumn::Select(C::SQLLiteralColumn(_)) => "SQLLiteralColumn",
        InspectionColumn::Row(column) => match column {
            RowColumn::Carry(_) => "RowCarryColumn",
            RowColumn::Value(_) => "RowValueColumn",
            RowColumn::AggregateKey(_) => "AggregateKeyColumn",
            RowColumn::AggregateProjection(_) => "AggregateProjectionColumn",
            RowColumn::AggregateValue(_) => "AggregateValueColumn",
            RowColumn::Window(_) => "WindowColumn",
            RowColumn::WindowProjection(_) => "WindowProjectionColumn",
            RowColumn::Collect(_) => "CollectColumn",
            RowColumn::ResultGroup(_) => "ResultGroupColumn",
        },
        InspectionColumn::Result(RC::ResultColumn(_)) => "ResultColumn",
        InspectionColumn::Result(RC::ResultGroupColumn(_)) => "ResultGroupColumn",
        InspectionColumn::Join(JoinOutput::Column(_)) => "JoinColumn",
        InspectionColumn::Join(JoinOutput::Withheld(_)) => "WithheldPort",
        InspectionColumn::Join(JoinOutput::Group(_)) => "ResultGroupColumn",
        InspectionColumn::Set(_) => "SetColumn",
        InspectionColumn::Values(_) => "ValuesOutputColumn",
    }
}

#[test]
fn emit_compiled_matches_the_oracle() {
    // The golden payloads and the nested-relation and JOIN builds of tests/nested.rs.
    let paths = std::env::var("PIETTO_COMPILED_LOWERING").map_or_else(
        |_| {
            ["lowering.jsonl", "nested.jsonl", "joins.jsonl"]
                .map(|name| format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR")))
                .to_vec()
        },
        |path| vec![path],
    );
    let data: String = (paths.iter())
        .map(|path| std::fs::read_to_string(path).expect("vectors"))
        .collect();
    let hook = crate::thread_hook::thread_panic_hook(|info| {
        let at = info
            .location()
            .map(|l| format!("{}:{}", l.file().rsplit('/').next().unwrap_or(""), l.line()))
            .unwrap_or_default();
        // The innermost pietto frames say which reader panicked (`PIETTO_TRACE=1`).
        let trace = if std::env::var_os("PIETTO_TRACE").is_some() {
            let text = std::backtrace::Backtrace::force_capture().to_string();
            let frames: Vec<&str> = (text.lines())
                .filter(|l| l.contains("pietto_") && !l.contains("tests::") && l.contains("::"))
                .map(str::trim)
                .take(6)
                .collect();
            format!(" [{}]", frames.join(" <- "))
        } else {
            String::new()
        };
        AT.with(|cell| *cell.borrow_mut() = at + &trace);
    });
    let (mut cells, mut equal) = (0, 0);
    let mut pending: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for line in data.lines() {
        let line = loads(&PyStr::from(line), &mut Hooks::default()).expect("line");
        cells += 1;
        match cell(&line) {
            Cell::Equal => equal += 1,
            Cell::Pending(message) => *pending.entry(message).or_default() += 1,
            Cell::Differ(detail) => failures.push(detail),
        }
    }
    drop(hook);
    eprintln!(
        "emit_compiled: {equal} / {cells} cells equal, {} pending, {} differ",
        pending.values().sum::<usize>(),
        failures.len()
    );
    for (message, count) in &pending {
        eprintln!("  pending {count}: {message}");
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for failure in &failures {
        *kinds
            .entry(failure.lines().next().unwrap_or_default().to_owned())
            .or_default() += 1;
    }
    for (kind, count) in &kinds {
        eprintln!("  differ {count}: {kind}");
    }
    for failure in failures.iter().take(5) {
        eprintln!("{failure}");
    }
    assert!(failures.is_empty(), "{} cells differ", failures.len());
    // A panic (a `todo!()` or a bug) is no witness: none may remain.
    assert!(pending.is_empty(), "pending: {pending:?}");
}

/// A compiled inspection's `ranges_of` takes only its retained subjects, the compiled refs and
/// the compiled scope: a project plan's scope is refused, as 0.2.3's
/// `project_sql_emission_inspection.py:110-112` raises ValueError for a reference outside
/// `origin_subjects` (lane mutgap-core4, emit-125).
#[test]
fn a_compiled_inspection_refuses_a_project_plan_scope() {
    use pietto_emit::_project::project_sql_emission_inspection::InspectionReference;
    use pietto_emit::_project::project_sql_emission_rendering::Subject;
    use pietto_emit::py::EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome;
    let manifest = env!("CARGO_MANIFEST_DIR");
    let data = std::fs::read_to_string(format!("{manifest}/tests/fixtures/lowering.jsonl"))
        .expect("vectors");
    let line = (data.lines())
        .map(|raw| loads(&PyStr::from(raw), &mut Hooks::default()).expect("line"))
        .find(|line| text(get(line, "outcome").expect("outcome")) == "ok")
        .expect("an accepted payload");
    let raw = text(get(&line, "payload").expect("payload"));
    let description = decode(raw.as_bytes()).expect("golden payload decodes");
    let pin = content_pin(&encode(&description).expect("encode")).expect("pin");
    let values = slot_values(&description);
    let (producer, compatibility) = (
        description.producer.clone(),
        description.compatibility.clone(),
    );
    let input = CompiledProjectInput::new(
        Arc::new(description),
        pin,
        producer,
        compatibility,
        Arc::new(Accepted),
    );
    let root = Arc::new(input.expect("root"));
    let (artifact, _) = emit_compiled(&root, &values, None, &pietto_compiled::ports::NoExec)
        .unwrap_or_else(|error| panic!("{}", rendered(&error)));
    let view = inspect_project_sql_emission(
        &InspectionArtifact::Compiled(artifact.clone()),
        &InspectionRequest::Compiled(artifact.request.clone()),
        &CompiledEmissionCheckImpl,
    )
    .expect("a compiled inspection");
    let directory =
        std::path::PathBuf::from(format!("{manifest}/tests/fixtures/retained/any-postgres"));
    let (outcome, ..) = pietto_emit::_project::project_sql_emission_cli::emit_project_as_main(
        &pyvalue::os::fsdecode(directory.as_os_str()),
        &"main.pietto".into(),
        "query",
        &"result".into(),
        "postgres",
        &"contract.json".into(),
        pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy::PreserveLiterals,
    );
    let Outcome::EmissionOutcome(outcome) = outcome else {
        panic!("a project emission")
    };
    let project = (outcome.artifact.as_ref())
        .and_then(|a| a.base())
        .expect("a project artifact");
    let scope = project.request.plan().expect("plan").scope.clone();
    let of = |subject| {
        view.ranges_of(&InspectionReference::Subject(subject))
            .map(|r| r.len())
    };
    assert_eq!(
        of(Subject::Scope(scope)),
        Err("Reference is not a retained compiled subject.".to_owned())
    );
    assert!(of(Subject::CompiledScope).is_ok());
}
