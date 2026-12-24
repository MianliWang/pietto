//! `prepare_projection`/`verify_projection` against the oracle over every VERIFIED
//! PostgreSQL/MySQL emission of the projects in pietto-emit's `verification_mutants.jsonl`; the
//! oracle facts are `tools/exec2/dump_projection.py` (191f0eed).
//! The MySQL statements of eight input projects that read a relation that MySQL stores twice, which
//! round 4 of lane marker refused, are dropped from the fixtures by hand but for
//! `S_set_boundaries/distinct_operand/mysql`, whose query now reads it by its name, and so is the
//! record of `O_result_sharing/order_limit_self_join/mysql`, whose other artifact its refused
//! query was.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_results::PortObject;
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_exec::_project::project_execution_projection::{
    DirectColumn, ExecutionProjection, ExecutionSourceColumn, prepare_projection, verify_projection,
};
use pietto_exec::ports::ExecutionChecksImpl;
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pietto_results::_project::project_result_contract::Raise;
use pietto_results::_project::project_result_output::Upward;

/// An upward object that is not an execution projection.
struct Foreign;
impl pietto_results::ports::UpwardObject for Foreign {}
impl pietto_results::ports::UpwardObjectMethods for Foreign {
    fn checks(&self) -> &dyn pietto_results::ports::ExecutionChecks {
        &ExecutionChecksImpl
    }
}
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|pair| &pair.1)
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// One canonical text for a fixture value (strings as Rust debug strings).
fn render(value: &Value) -> String {
    match value {
        Value::Str(_) => format!("{:?}", s(value)),
        Value::Int(i) => i.decimal_unlimited(),
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(render).collect::<Vec<_>>().join(",")
        ),
        other => panic!("unexpected {other:?}"),
    }
}

fn raised(error: &Raise) -> String {
    let (class, text) = match error {
        Raise::Result(e) => ("ResultError", e.category.clone()),
        Raise::Other(r) => (r.class, r.message.clone()),
        Raise::Meaning(_) => ("ScalarMeaningError", String::new()),
    };
    format!("[\"raise\",{class:?},{text:?}]")
}

fn outcome<T>(result: Result<&[T], Raise>) -> String {
    match result {
        Ok(columns) => format!("[\"ok\",{}]", columns.len()),
        Err(error) => raised(&error),
    }
}

/// `verify_projection` through results' `ExecutionChecks` port (`ExecutionChecksImpl`): the same
/// outcome, and on success the projection's own columns (by allocation) and fields.
fn via_port(projection: &Arc<ExecutionProjection>, artifact: &Artifact) -> String {
    use pietto_results::ports::ExecutionChecks;
    let held = artifact.held();
    let upward: Upward = projection.clone();
    match ExecutionChecksImpl.verify_projection(&upward, &held) {
        Ok(columns) => {
            assert_eq!(columns.len(), projection.columns.len());
            for (got, own) in columns.iter().zip(&projection.columns) {
                assert!(std::ptr::addr_eq(
                    Arc::as_ptr(&got.column),
                    Arc::as_ptr(own)
                ));
                assert!(got.ordinal == own.ordinal && got.label == own.label);
                assert!(Arc::ptr_eq(&got.source_field, &own.source_field));
            }
            format!("[\"ok\",{}]", columns.len())
        }
        Err(error) => raised(&error),
    }
}

fn port_name(port: &PortObject) -> &'static str {
    match port {
        PortObject::Port(_) => "ProjectSQLPort",
        PortObject::Result(_) => "ProjectSQLResultPort",
        PortObject::Join(_) => "ProjectSQLJoinPort",
        PortObject::Stage(_) => "ProjectSQLStagePort",
        PortObject::Compiled(_) => "CompiledSQLPort",
        PortObject::CompiledResult(_) => "CompiledResultPort",
        PortObject::Column(_) => "StageColumn",
    }
}

fn column(c: &ExecutionSourceColumn, artifact: &Artifact) -> String {
    let original = match c.original {
        DirectColumn::Carry(_) => "RowCarryColumn",
        DirectColumn::Value(_) => "RowValueColumn",
        DirectColumn::Result(_) => "ResultColumn",
    };
    let index = artifact
        .fields()
        .sources()
        .iter()
        .flat_map(|s| &s.fields)
        .position(|f| Arc::ptr_eq(f, &c.source_field))
        .expect("a source field");
    format!(
        "[{original:?},{},{:?},{:?},{index}]",
        c.ordinal,
        c.label,
        port_name(&c.export)
    )
}

#[test]
fn projections_match_the_oracle() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let projects: HashMap<String, Value> = std::fs::read_to_string(
        manifest.join("../pietto-emit/tests/fixtures/verification_mutants.jsonl"),
    )
    .expect("projects")
    .lines()
    .map(|line| {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        (s(get(&record, "project").expect("project")), record)
    })
    .collect();
    let data =
        std::fs::read_to_string(manifest.join("tests/fixtures/projection.jsonl")).expect("fixture");
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("projection");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cells, mut failures) = (0, Vec::new());
    let records: Vec<_> = data
        .lines()
        .map(|line| {
            let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
            (s(get(&record, "project").expect("project")), record)
        })
        .collect();
    for (number, (project, record)) in records.iter().enumerate() {
        let source = &projects[project];
        let root = base.join(number.to_string());
        let Some(Value::Object(files)) = get(source, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let family = s(get(source, "family").expect("family"));
        let policy = match s(get(source, "policy").expect("policy")).as_str() {
            "preserve" => ProjectSQLLiteralPolicy::PreserveLiterals,
            _ => ProjectSQLLiteralPolicy::BindSafeLiterals,
        };
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        let mut verified = Vec::new();
        for owner in &context.owners {
            if let Outcome::EmissionOutcome(outcome) =
                _emit_owner(&context, owner, &family, policy, false)
                && outcome.status == "VERIFIED"
                && let Some(artifact) = outcome.artifact.clone()
            {
                verified.push(Artifact::EmissionArtifact(artifact));
            }
        }
        // Both targets now verify the FULL owner. Projection and foreign-root
        // checks use the same ports as the independently recorded native FULL.
        let expected = match project.as_str() {
            "project/V_join_full/null_keys/mysql"
            | "project/Z_aggregate_joined/full_restricted/mysql" => {
                let native = project.replace("/mysql", "/postgres");
                &records
                    .iter()
                    .find(|(name, _)| *name == native)
                    .expect("native FULL")
                    .1
            }
            _ => record,
        };
        let Some(Value::Array(wants)) = get(expected, "artifacts") else {
            panic!("artifacts")
        };
        assert_eq!(wants.len(), verified.len(), "{project}: verified artifacts");
        for (position, (want, artifact)) in wants.iter().zip(&verified).enumerate() {
            cells += 1;
            let mut got = Vec::new();
            let ast = match &artifact.fields() {
                pietto_exec::py::ArtifactFields::Project(a) => match &a.ast {
                    Q::SQLSelect(_) => "SQLSelect",
                    Q::SQLRowQuery(_) => "SQLRowQuery",
                    Q::SQLJoinQuery(_) => "SQLJoinQuery",
                    Q::CompiledSQLQuery(_) => "CompiledSQLQuery",
                },
                pietto_exec::py::ArtifactFields::Compiled(_) => "CompiledSQLQuery",
            };
            got.push(("ast", format!("{ast:?}")));
            match prepare_projection(artifact) {
                Err(error) => got.push(("prepare", raised(&error))),
                Ok(projection) => {
                    let columns: Vec<String> = projection
                        .columns
                        .iter()
                        .map(|c| column(c, artifact))
                        .collect();
                    let mut text = String::from("[\"ok\"");
                    for c in &columns {
                        text.push(',');
                        text.push_str(c);
                    }
                    text.push(']');
                    got.push(("prepare", text));
                    let other = &verified[(position + 1) % verified.len()];
                    got.push(("other", outcome(verify_projection(&projection, other))));
                    got.push(("other", via_port(&projection, other)));
                    let foreign: Upward = Arc::new(Foreign);
                    let held = artifact.held();
                    use pietto_results::ports::ExecutionChecks;
                    match ExecutionChecksImpl.verify_projection(&foreign, &held) {
                        Err(Raise::Result(e)) if e.category == "EXECUTION_PROJECTION_ROOT" => {}
                        _ => failures.push(format!("{project} #{position}: foreign projection")),
                    }
                    let mut reversed = projection.columns.clone();
                    reversed.reverse();
                    let reversed = ExecutionProjection {
                        artifact: projection.artifact.clone(),
                        columns: reversed,
                    };
                    got.push(("reversed", outcome(verify_projection(&reversed, artifact))));
                    got.push(("reversed", via_port(&Arc::new(reversed), artifact)));
                    let mut dropped = projection.columns.clone();
                    dropped.pop();
                    let dropped = ExecutionProjection {
                        artifact: projection.artifact.clone(),
                        columns: dropped,
                    };
                    got.push(("dropped", outcome(verify_projection(&dropped, artifact))));
                    got.push(("dropped", via_port(&Arc::new(dropped), artifact)));
                }
            }
            for (key, text) in got {
                let expected = render(get(want, key).expect(key));
                if expected != text {
                    failures.push(format!("{project} #{position} {key}: {text} != {expected}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {cells}:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!("projection oracle: {cells}/{cells} artifacts equal");
}
