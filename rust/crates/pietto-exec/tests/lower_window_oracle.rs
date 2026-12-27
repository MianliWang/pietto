//! `lower_window` against the oracle: every window column of every unit of the VERIFIED
//! emissions of the corpus projects that use a window (copied in-crate from
//! `baseline/corpus/inputs/project`), lowered with three key sets and rendered; the oracle facts
//! are `tools/exec2/dump_lower_window.py` (191f0eed).
//! The fixtures' MySQL facts hold the statement's optimizer hint, added by hand.
#![allow(clippy::arc_with_non_send_sync)] // syntax holds non-Sync plan values; the test is single-threaded

use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{RowColumn, Unit, query_units};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_exec::_project::project_refinement_order::{
    CoordinateAddress as Address, integer_coordinate,
};
use pietto_exec::_project::project_refinement_rendering::{
    Relation, Select, Source, Statement, render,
};
use pietto_exec::_project::project_refinement_windows::{WindowRequest, lower_window};
use pietto_exec::py::EmissionArtifactOrCompiledEmissionArtifact as Artifact;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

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

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

fn int(value: &Value) -> usize {
    let Value::Int(value) = value else {
        panic!("not an int")
    };
    value.decimal_unlimited().parse().expect("int")
}

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

#[test]
fn lower_window_matches_the_oracle() {
    let keys: [Vec<String>; 3] = [
        vec!["id".into()],
        Vec::new(),
        vec!["k1".into(), "k2".into()],
    ];
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let corpus = crate::recorded_orders::tree(&manifest.join("tests/fixtures/corpus/project"));
    let data = std::fs::read_to_string(manifest.join("tests/fixtures/lower_window.jsonl"))
        .expect("fixture");
    let (mut cells, mut failures) = (0, Vec::new());
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let family = project.rsplit('/').next().expect("family").to_owned();
        let Ok(context) =
            _prepare_emission_context(&corpus.join(&project), &"contract.json".into())
        else {
            panic!("{project}: no emission context")
        };
        for want in items(get(&record, "artifacts")) {
            let owner = int(get(want, "owner"));
            let Outcome::EmissionOutcome(outcome) = _emit_owner(
                &context,
                &context.owners[owner],
                &family,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                false,
            ) else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let emitted = outcome.artifact.clone().expect("a verified artifact");
            let base = emitted.base().expect("an exact artifact");
            let units: &[Unit] = match &base.ast {
                Q::SQLRowQuery(_) | Q::SQLJoinQuery(_) => query_units(&base.ast),
                _ => &[],
            };
            let mut got = Vec::new();
            for (u, unit) in units.iter().enumerate() {
                let Unit::Row(row) = unit else { continue };
                for (c, column) in row.columns.iter().enumerate() {
                    let RowColumn::Window(column) = column else {
                        continue;
                    };
                    for keys in &keys {
                        let fact = match lower_window(
                            column,
                            WindowRequest::Project(&base.request),
                            &base.arena,
                            "rel",
                            "a",
                            keys,
                            &(0..keys.len() as i64)
                                .map(|k| Arc::new(integer_coordinate(Address::Int(k), 0, 1)))
                                .collect::<Vec<_>>(),
                            "p_",
                            false,
                        ) {
                            Err(error) => format!("[\"lower\",\"ValueError\",{:?}]", error.0),
                            Ok((ctes, value)) => {
                                let statement = Arc::new(Statement {
                                    ctes,
                                    query: Arc::new(Select::new(
                                        vec![("w".to_owned(), value)],
                                        Some(Source::Relation(Arc::new(Relation {
                                            name: vec!["rel".to_owned()],
                                            alias: "a".to_owned(),
                                        }))),
                                    )),
                                });
                                let artifact = Artifact::EmissionArtifact(emitted.clone());
                                match render(&statement, &artifact, &[], None, None) {
                                    Ok(native) => format!(
                                        "[{:?}]",
                                        crate::recorded_orders::plain(
                                            std::str::from_utf8(&native.sql).expect("UTF-8")
                                        )
                                    ),
                                    Err(error) => format!(
                                        "[\"render\",{:?},{:?}]",
                                        error.class, error.message
                                    ),
                                }
                            }
                        };
                        got.push((u, c, fact));
                    }
                }
            }
            let wants = items(get(want, "facts"));
            if got.len() != wants.len() {
                failures.push(format!(
                    "{project} owner {owner}: {} facts != {}",
                    got.len(),
                    wants.len()
                ));
                continue;
            }
            for ((u, c, fact), expected) in got.iter().zip(wants) {
                cells += 1;
                let e = items(expected);
                let expected_fact = items(&e[2])
                    .iter()
                    .map(|v| format!("{:?}", s(v)))
                    .collect::<Vec<_>>()
                    .join(",");
                if (*u, *c) != (int(&e[0]), int(&e[1])) || *fact != format!("[{expected_fact}]") {
                    failures.push(format!(
                        "{project} owner {owner} unit {u} column {c}:\n  {fact}\n  [{expected_fact}]"
                    ));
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
    println!("lower_window oracle: {cells}/{cells} facts equal");
}
