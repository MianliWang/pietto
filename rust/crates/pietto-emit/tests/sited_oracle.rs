//! The compiled SITED readers of `project_sql_emission_joins` (`compiled_joined_sited`,
//! `compiled_sited_problem`) against the oracle dump `tools/emit2/dump_sited.py`: generated
//! record maps x executable sets. A line lists every answer Python can give over the iteration
//! orders of `executable` (its set order follows the hash seed); Rust's hash order gives one.
use std::collections::HashSet;
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_joins as joining;
use pietto_project_base::_project::project_compiled_schema::{
    _read, Address, Record, SchemaError, address_read,
};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use pyvalue::json::{Key, Value as Json};

fn get<'a>(object: &'a Json, key: &str) -> &'a Json {
    match object {
        Json::Object(pairs) => pairs
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v)
            .expect("a key"),
        _ => panic!("not an object"),
    }
}

fn array(value: &Json) -> &[Json] {
    match value {
        Json::Array(items) => items,
        _ => panic!("not an array"),
    }
}

fn address(value: &Json) -> Address {
    address_read(array(value)).expect("an address")
}

fn shown<T>(result: _Compiled<T>, show: impl Fn(&T) -> Json) -> Json {
    match result {
        Ok(value) => show(&value),
        Err(SchemaError::Python(class) | SchemaError::Raised(class, _)) => Json::Object(vec![(
            Key::Str(pyvalue::PyStr::from("exc")),
            Json::Str(pyvalue::PyStr::from(class)),
        )]),
        Err(SchemaError::Compiled(error)) => panic!("CompiledError {}", error.0),
    }
}

#[test]
fn sited_readers_match_the_oracle() {
    let data = include_str!("fixtures/sited.vectors");
    let mut cases = 0;
    for raw in data.lines() {
        let line = pyvalue::json_read::loads(
            &pyvalue::PyStr::from(raw),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .expect("a JSON line");
        let mut records = _CompiledRecords::new();
        for record in array(get(&line, "records")) {
            let [at, values] = array(record) else {
                panic!("a record pair")
            };
            let at = address(at);
            let values = array(values)
                .iter()
                .map(|v| _read(v).expect("a wire value"))
                .collect();
            records.insert(
                Arc::new(at.clone()),
                Arc::new(Record {
                    address: at,
                    values,
                }),
            );
        }
        let executable: HashSet<Address> = array(get(&line, "executable"))
            .iter()
            .map(address)
            .collect();
        let joined = shown(joining::compiled_joined_sited(&records, &executable), |b| {
            Json::Bool(*b)
        });
        let problem = shown(
            joining::compiled_sited_problem(&records, &executable),
            |p| {
                p.as_deref()
                    .map_or(Json::Null, |c| Json::Str(pyvalue::PyStr::from(c)))
            },
        );
        for (got, key) in [(joined, "joined"), (problem, "problem")] {
            let answers = array(get(&line, key));
            assert!(
                answers.contains(&got),
                "{key}: {got:?} not in {answers:?}\n{raw}"
            );
        }
        cases += 1;
    }
    assert!(cases > 3000, "{cases}");
}
