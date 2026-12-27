//! `_project.project_execution_nested.collection_operations` against the oracle: the cases of
//! `tools/exec2/dump_nested.py` (oracle 191f0eed). `PIETTO_NESTED=<file>` runs another dump.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_execution_nested::collection_operations;
use pietto_project_base::_project::project_compiled_schema::{
    Address, Record, Records, Value as Field, fields_of,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no {name}"))
}

fn arr(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}")
    };
    items
}

fn s(value: &Value) -> String {
    let Value::Str(text) = value else {
        panic!("not a string: {value:?}")
    };
    text.as_str().expect("UTF-8").to_owned()
}

/// A record's first field as the dump spells it: null, a string or a list of strings.
fn field(value: &Value) -> Field {
    match value {
        Value::Null => Field::None,
        Value::Str(_) => Field::Str(s(value)),
        other => Field::Tuple(arr(other).iter().map(|item| Field::Str(s(item))).collect()),
    }
}

#[test]
fn collection_operations_match_the_oracle() {
    let path = std::env::var("PIETTO_NESTED").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/nested.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut maps = 0;
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let mut records = Records::new();
        for item in arr(get(&record, "records")) {
            let item = arr(item);
            let Value::Int(position) = &item[1] else {
                panic!("{line}")
            };
            let address = Address::new(
                &s(&item[0]),
                position.decimal_unlimited().parse().expect("i64"),
            );
            let mut values = vec![Field::None; fields_of(&address.kind).expect("a kind").len()];
            values[0] = field(&item[2]);
            records.insert(
                Arc::new(address.clone()),
                Arc::new(Record { address, values }),
            );
        }
        let expected: Vec<String> = arr(get(&record, "ops")).iter().map(s).collect();
        let found: Vec<String> = collection_operations(&records).into_iter().collect();
        assert_eq!(found, expected, "{line}");
        maps += 1;
    }
    assert!(maps > 0);
}
