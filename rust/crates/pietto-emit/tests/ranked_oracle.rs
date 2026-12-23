//! The compiled ranked and spread cell readers of `project_sql_emission_aggregation`
//! (`ranked_records`, `mysql_compiled_spread_cell`) against the oracle dump
//! `tools/emit2/dump_ranked.py`: the corpus bundles whose entry reaches an aggregate and the
//! oracle tests' six ranked MySQL bundles, each as is and under seeded one-edit mutants.
//! The fixtures' MySQL texts carry the statement's optimizer hint, added by hand.
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_aggregation as grouping;
use pietto_project_base::_project::project_compiled_schema::{
    _read, Address, Record, SchemaError, Value, address_read,
};
use pietto_project_core::_project::project_completed_semantics::{_Compiled, _CompiledRecords};
use pyvalue::json::{Key, Value as Json};

fn find<'a>(object: &'a Json, key: &str) -> Option<&'a Json> {
    match object {
        Json::Object(pairs) => pairs
            .iter()
            .find(|(k, _)| matches!(k, Key::Str(s) if s.as_str() == Some(key)))
            .map(|(_, v)| v),
        _ => panic!("not an object"),
    }
}

fn get<'a>(object: &'a Json, key: &str) -> &'a Json {
    find(object, key).expect("a key")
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

fn text(value: &Json) -> &str {
    match value {
        Json::Str(s) => s.as_str().expect("utf-8"),
        _ => panic!("not a str"),
    }
}

fn shown(result: _Compiled<Option<Address>>) -> Json {
    match result {
        Ok(None) => Json::Null,
        Ok(Some(at)) => Json::Array(vec![
            Json::Str(pyvalue::PyStr::from(at.kind.as_str())),
            Json::Int(pyvalue::PyInt::from(at.position)),
        ]),
        Err(SchemaError::Python(class) | SchemaError::Raised(class, _)) => Json::Object(vec![(
            Key::Str(pyvalue::PyStr::from("exc")),
            Json::Str(pyvalue::PyStr::from(class)),
        )]),
        Err(SchemaError::Compiled(error)) => panic!("CompiledError {}", error.0),
    }
}

fn record(at: Address, values: Vec<Value>) -> Arc<Record> {
    Arc::new(Record {
        address: at,
        values,
    })
}

#[test]
fn ranked_and_spread_readers_match_the_oracle() {
    let data = include_str!("fixtures/ranked.vectors");
    let (mut base, mut query) = (_CompiledRecords::new(), None);
    let (mut cases, mut ranked) = (0, 0);
    for raw in data.lines() {
        let line = pyvalue::json_read::loads(
            &pyvalue::PyStr::from(raw),
            &mut pyvalue::json_read::Hooks::default(),
        )
        .expect("a JSON line");
        if let Some(body) = find(&line, "records") {
            base = _CompiledRecords::new();
            for item in array(body) {
                let [at, values] = array(item) else {
                    panic!("a record pair")
                };
                let at = address(at);
                let values = array(values)
                    .iter()
                    .map(|v| _read(v).expect("a wire value"))
                    .collect();
                base.insert(Arc::new(at.clone()), record(at, values));
            }
            query = Some(address(get(&line, "query")));
            continue;
        }
        let mut records = base.clone();
        let edit = array(get(&line, "edit"));
        match text(&edit[0]) {
            "none" => {}
            "del" => {
                records.shift_remove(&address(&edit[1]));
            }
            "add_param" => {
                let at = Address {
                    kind: "parameter".to_owned(),
                    position: 0,
                };
                let values = vec![
                    Value::None,
                    Value::None,
                    Value::None,
                    Value::Str("Int".to_owned()),
                    Value::Bool(false),
                    Value::None,
                ];
                records.insert(Arc::new(at.clone()), record(at, values));
            }
            "set" => {
                let at = address(&edit[1]);
                let Json::Int(index) = &edit[2] else {
                    panic!("an index")
                };
                let index: usize = index.decimal_unlimited().parse().expect("an index");
                let mut values = records[&at].values.clone();
                values[index] = _read(&edit[3]).expect("a wire value");
                records.insert(Arc::new(at.clone()), record(at, values));
            }
            other => panic!("edit {other}"),
        }
        let entry = records[query.as_ref().expect("a base")].clone();
        let got = shown(grouping::ranked_records(&records, &entry, None));
        ranked += usize::from(matches!(got, Json::Array(_)));
        assert_eq!(got, *get(&line, "ranked"), "ranked\n{raw}");
        let [only, answer] = array(get(&line, "only")) else {
            panic!("an only pair")
        };
        let got = shown(grouping::ranked_records(
            &records,
            &entry,
            Some(&address(only)),
        ));
        assert_eq!(got, *answer, "only\n{raw}");
        // Changed since the oracle: a header parameter leaves the cell as it is.
        let unread = (text(&edit[0]) == "add_param")
            .then(|| shown(grouping::mysql_compiled_spread_cell(&base, &entry)));
        let got = shown(grouping::mysql_compiled_spread_cell(&records, &entry));
        assert_eq!(
            got,
            *unread.as_ref().unwrap_or(get(&line, "spread")),
            "spread\n{raw}"
        );
        cases += 1;
    }
    assert!(cases > 7000 && ranked > 3000, "{cases} {ranked}");
}

#[test]
fn mysql_first_and_last_keep_distinct_ranks_for_the_same_input() {
    use crate::forge::{Record as Project, assert_bytes_unverified, build_case};
    use pyvalue::json_read::{Hooks, loads};

    let records = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/project_witnesses.jsonl"),
    )
    .expect("project witnesses");
    let record = records
        .lines()
        .map(|line| loads(&pyvalue::PyStr::from(line), &mut Hooks::default()).expect("project"))
        .find(|item| text(get(item, "name")) == "mysql_first_ranked_partition")
        .expect("ranked MySQL input");
    let files = get(&record, "files");
    let source = text(get(files, "main.pietto")).replace(
        "f = first(v_int, order by id)",
        "f = first(v_int, order by id)\n        l = last(v_int, order by id)",
    );
    let case = build_case(&Project {
        test: text(get(&record, "name")).into(),
        call: 0,
        files: [("main.pietto".into(), source)].into(),
        contract: text(get(files, "contract.json")).into(),
        policy: "preserve_literals".into(),
    });
    let sql = std::str::from_utf8(&case.artifact().rendered.sql).expect("SQL");
    assert!(sql.contains(" ASC) AS `r1`") && sql.contains(" DESC) AS `r2`"));
    for (from, to) in [("`r1` = 1", "`r2` = 1"), ("AS `r2`", "AS `r1`")] {
        assert_bytes_unverified(&case, &sql.replacen(from, to, 1), from);
    }
}
