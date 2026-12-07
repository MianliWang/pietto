//! `_project.project_sqlite_result._value` against the oracle: the cases of
//! `tools/exec2/dump_sqlite_value.py` (oracle 191f0eed).

use std::path::PathBuf;

use pietto_exec::_project::project_sqlite_result::_value;
use pietto_results::_project::project_arrow_result::Value as Cell;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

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

/// A tagged value (`dump_sqlite_value.tag`); "other" stands for every type `_value` refuses.
fn cell(value: &Value) -> Cell {
    let items = arr(value);
    match s(&items[0]).as_str() {
        "bool" => Cell::Bool(matches!(items[1], Value::Bool(true))),
        "int" => Cell::Int(PyInt::parse(&PyStr::from(s(&items[1]).as_str())).expect("int")),
        "float" => {
            Cell::Float(pyvalue::float::fromhex(&PyStr::from(s(&items[1]).as_str())).expect("hex"))
        }
        "str" => Cell::Str(PyStr::from(s(&items[1]).as_str())),
        "none" => Cell::None,
        _ => Cell::Other,
    }
}

/// The record's spelling of a result: its tag and value text.
fn spell(value: &Cell) -> String {
    match value {
        Cell::Bool(b) => format!("bool {}", if *b { "True" } else { "False" }),
        Cell::Int(n) => format!("int {}", n.decimal_unlimited()),
        Cell::Float(x) => format!("float {}", pyvalue::float::hex(*x)),
        Cell::Str(t) => format!("str {}", t.as_str().expect("UTF-8")),
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn sqlite_cell_values_match_the_oracle() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sqlite_value.jsonl");
    let data = std::fs::read_to_string(path).expect("fixture");
    let mut cases = 0;
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let found = match _value(&s(get(&record, "kind")), &cell(get(&record, "value"))) {
            Ok(value) => format!("ok {}", spell(&value)),
            Err(error) => format!("err ResultError {}", error.category),
        };
        let out = arr(get(&record, "out"));
        let expected = if s(&out[0]) == "ok" {
            let tagged = arr(&out[1]);
            let text = match &tagged[1] {
                Value::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
                other => s(other),
            };
            format!("ok {} {text}", s(&tagged[0]))
        } else {
            format!("err {} {}", s(&out[1]), s(&out[2]))
        };
        assert_eq!(found, expected, "{line}");
        cases += 1;
    }
    eprintln!("sqlite_value: {cases} cases equal");
    assert!(cases > 0);
}
