//! `_project.project_sql_emission_sum_forms` and `_project.project_sql_emission_levels` against
//! the oracle: the records of `tools/emit3/dump_levels.py` (oracle 191f0eed), `{"f", "a", "r"}`
//! per call, the recorded test-suite calls and their mutants. `PIETTO_LEVELS=<file>` runs another
//! dump instead of the fixture. A call where Python raises is counted, not compared.

use pietto_emit::_project::project_sql_emission_levels::chain;
use pietto_emit::_project::project_sql_emission_sum_forms::{Lv, carrier, paired};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn lv(value: &Value) -> Lv {
    match value {
        Value::Null => Lv::None,
        Value::Bool(flag) => Lv::Bool(*flag),
        Value::Int(int) => Lv::Int(int.decimal_unlimited().parse().expect("an i64")),
        Value::Str(text) => Lv::Str(text.as_str().expect("UTF-8").to_owned()),
        Value::Array(items) => Lv::Tuple(items.iter().map(lv).collect()),
        Value::Object(pairs) => match &pairs[..] {
            [(Key::Str(name), Value::Str(repr))] if name.as_str() == Some("float") => {
                Lv::Float(repr.as_str().expect("UTF-8").parse().expect("a float"))
            }
            _ => panic!("not a level value: {value:?}"),
        },
        Value::Float(_) => panic!("floats are written as {{\"float\": repr}}"),
    }
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(pairs) = value else {
        panic!("not an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
}

#[test]
fn levels_match_oracle() {
    let path = std::env::var("PIETTO_LEVELS").unwrap_or_else(|_| {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/levels.jsonl").into()
    });
    let text = std::fs::read_to_string(&path).expect("the dump");
    let (mut equal, mut raised, mut total) = (0, 0, 0);
    let mut failures = Vec::new();
    for line in text.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let name = field(&record, "f");
        let Value::Array(arguments) = field(&record, "a") else {
            panic!("arguments")
        };
        let result = field(&record, "r");
        total += 1;
        if matches!(result, Value::Object(_)) {
            raised += 1;
            continue;
        }
        let call = || match name {
            Value::Str(name) if name.as_str() == Some("paired") => {
                let preserve = matches!(arguments[1], Value::Bool(true));
                let clauses = arguments.get(2).map_or(Lv::Tuple(vec![]), lv);
                let organized = arguments.get(3).map_or(Lv::None, lv);
                Value::Bool(paired(&lv(&arguments[0]), preserve, &clauses, &organized))
            }
            Value::Str(name) if name.as_str() == Some("chain") => {
                Value::Bool(chain(&lv(&arguments[0])))
            }
            _ => {
                let representation = match &arguments[0] {
                    Value::Str(text) => Some(text.as_str().expect("UTF-8").to_owned()),
                    _ => None,
                };
                carrier(representation.as_deref())
                    .map_or(Value::Null, |text| Value::Str(PyStr::from(text.as_str())))
            }
        };
        let found = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)) {
            Ok(found) => found,
            Err(_) => Value::Str(PyStr::from("<rust panicked>")),
        };
        if found == *result {
            equal += 1;
        } else if failures.len() < 10 {
            failures.push(format!("{line}\n  rust: {found:?}"));
        }
    }
    eprintln!(
        "{equal}/{} equal ({raised} raised in Python, not compared)",
        total - raised
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(equal > 0);
}
