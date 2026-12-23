//! `_row_upper_bound` against the oracle over the unit graphs of every VERIFIED
//! PostgreSQL/MySQL emission of the corpus projects that use collect or unnest; the projects and
//! the oracle facts are `tools/exec2/dump_row_bounds.py` (191f0eed).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast::{Producer, query_units};
use pietto_emit::_project::project_sql_emission_cli::{_emit_owner, _prepare_emission_context};
use pietto_emit::_project::project_sql_emission_contract::BoundSource;
use pietto_emit::_project::project_sql_emission_rows::PlanRef;
use pietto_emit::py::{
    EmissionOutcomeOrDuckDBEmissionOrSQLiteEmission as Outcome,
    SQLSelectOrSQLRowQueryOrSQLJoinQuery as Q,
};
use pietto_exec::_project::project_execution_nested::_row_upper_bound;
use pietto_plan::_project::project_sql_plan_literals::ProjectSQLLiteralPolicy;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

const COUNTS: [i64; 6] = [0, 1, 3, 7, 64, 1000];
const GROUPS: [i64; 5] = [0, 1, 2, 16, 17];
const LIMITS: [i64; 5] = [1, 16, 64, 1000, 1 << 20];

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

fn items(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array")
    };
    items
}

fn fact(value: &Value) -> String {
    match value {
        Value::Int(i) => i.decimal_unlimited(),
        _ => s(value),
    }
}

#[test]
fn row_bounds_match_the_oracle() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let projects: HashMap<String, Value> =
        std::fs::read_to_string(fixtures.join("row_bounds_projects.jsonl"))
            .expect("projects")
            .lines()
            .map(|line| {
                let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
                (s(get(&record, "project")), record)
            })
            .collect();
    // 0.2.3 gave a collection's bounds the label of the source check's.
    let data = std::fs::read_to_string(fixtures.join("row_bounds.jsonl"))
        .expect("fixture")
        .replace(
            "POSTGRES_SOURCE_RESOURCE_LIMIT",
            "COLLECTION_RESOURCE_LIMIT",
        );
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("row_bounds");
    let _ = std::fs::remove_dir_all(&base);
    let (mut cells, mut failures) = (0, Vec::new());
    for (number, line) in data.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let project = s(get(&record, "project"));
        let source = &projects[&project];
        let root = base.join(number.to_string());
        let Value::Object(files) = get(source, "files") else {
            panic!("files")
        };
        for (name, text) in files {
            let Key::Str(name) = name else { panic!("name") };
            let file = root.join(name.as_str().expect("UTF-8"));
            std::fs::create_dir_all(file.parent().expect("parent")).expect("dir");
            std::fs::write(&file, s(text)).expect("file");
        }
        let family = s(get(source, "family"));
        let Ok(context) = _prepare_emission_context(&root, &"contract.json".into()) else {
            panic!("{project}: no emission context")
        };
        for want in items(get(&record, "artifacts")) {
            let Value::Int(owner) = get(want, "owner") else {
                panic!("owner")
            };
            let owner: usize = owner.decimal_unlimited().parse().expect("owner");
            let Outcome::EmissionOutcome(outcome) = _emit_owner(
                &context,
                &context.owners[owner],
                &family,
                ProjectSQLLiteralPolicy::PreserveLiterals,
                false,
            ) else {
                panic!("{project} owner {owner}: not an emission outcome")
            };
            let artifact = outcome.artifact.clone().expect("a verified artifact");
            let base = artifact.base().expect("an exact artifact");
            let units = match &base.ast {
                Q::SQLRowQuery(_) | Q::SQLJoinQuery(_) => query_units(&base.ast),
                _ => panic!("{project} owner {owner}: not a row or JOIN query"),
            };
            let sources: &[Arc<BoundSource>] = &base.request.sources;
            let plan = base.request.plan().expect("plan");
            for (position, (unit, rows)) in units.iter().zip(items(get(want, "units"))).enumerate()
            {
                let unit = Producer::Unit(unit.clone());
                for (k, row) in items(rows).iter().enumerate() {
                    let mut counts: HashMap<Arc<BoundSource>, i64> = sources
                        .iter()
                        .enumerate()
                        .map(|(i, s)| (s.clone(), COUNTS[(i + k) % 6]))
                        .collect();
                    if k == 6
                        && let Some(first) = sources.first()
                    {
                        counts.remove(first);
                    }
                    let groups: HashMap<PlanRef, i64> = plan
                        .unnests
                        .iter()
                        .enumerate()
                        .map(|(j, u)| (PlanRef::Project(u.collect.clone()), GROUPS[(j + k) % 5]))
                        .collect();
                    for (limit, expected) in LIMITS.iter().zip(items(row)) {
                        cells += 1;
                        let got = match _row_upper_bound(&unit, &counts, &groups, *limit) {
                            Ok(value) => value.to_string(),
                            Err(error) => format!("ExecutionError:{}", error.0),
                        };
                        if got != fact(expected) {
                            failures.push(format!(
                                "{project} owner {owner} unit {position} scenario {k} limit {limit}: {got} != {}",
                                fact(expected)
                            ));
                        }
                    }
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
    println!("row bounds oracle: {cells}/{cells} bounds equal");
}
