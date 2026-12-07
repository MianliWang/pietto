//! `_project.project_postgres_source_assurance.parse_native` and `nodes` against the oracle:
//! the cases of `tools/exec2/dump_pg_native.py` (oracle 191f0eed) over captured PG18 view trees,
//! their mutations and synthetic token soups. `PIETTO_PG_NATIVE=<file>` runs another dump.

use std::path::PathBuf;

use pietto_exec::_project::project_postgres_source_assurance::{Native, Step, nodes, parse_native};
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};
use pyvalue::{PyInt, PyStr};

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Object(pairs) = value else {
        return None;
    };
    pairs
        .iter()
        .find(|(key, _)| *key == Key::Str(PyStr::from(name)))
        .map(|(_, value)| value)
}

fn key(name: &str) -> Key {
    Key::Str(PyStr::from(name))
}

fn int(n: i128) -> Value {
    Value::Int(PyInt::parse(&PyStr::from(n.to_string().as_str())).expect("an int"))
}

fn value(native: &Native) -> Value {
    match native {
        Native::None => Value::Null,
        Native::Bool(b) => Value::Bool(*b),
        Native::Int(n) => int(*n),
        Native::Str(text) => Value::Str(PyStr::from(text.as_str())),
        Native::List(items) => Value::Object(vec![(
            key("t"),
            Value::Array(items.iter().map(value).collect()),
        )]),
        Native::Node(node) => Value::Object(vec![
            (key("n"), Value::Str(PyStr::from(node.tag.as_str()))),
            (
                key("f"),
                Value::Array(
                    node.fields
                        .iter()
                        .map(|(k, v)| {
                            Value::Array(vec![Value::Str(PyStr::from(k.as_str())), value(v)])
                        })
                        .collect(),
                ),
            ),
        ]),
    }
}

#[test]
fn parse_native_matches_the_oracle() {
    let path = std::env::var("PIETTO_PG_NATIVE").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pg_native.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let (mut parsed, mut refused) = (0, 0);
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let Some(Value::Str(text)) = get(&record, "text") else {
            panic!("no text")
        };
        let expected = get(&record, "out").expect("out");
        match parse_native(text.as_str().expect("UTF-8")) {
            Err(error) => {
                assert_eq!(
                    get(expected, "err"),
                    Some(&Value::Str(PyStr::from(error.0.as_str()))),
                    "{line}"
                );
                refused += 1;
            }
            Ok(found) => {
                assert_eq!(&value(&found), expected, "{line}");
                let walked = Value::Array(
                    nodes(&found, &[])
                        .iter()
                        .map(|(path, node)| {
                            Value::Array(vec![
                                Value::Array(
                                    path.iter()
                                        .map(|step| match step {
                                            Step::Field(name) => {
                                                Value::Str(PyStr::from(name.as_str()))
                                            }
                                            Step::Index(i) => int(i128::from(*i)),
                                        })
                                        .collect(),
                                ),
                                Value::Str(PyStr::from(node.tag.as_str())),
                                int(node.fields.len() as i128),
                            ])
                        })
                        .collect(),
                );
                assert_eq!(Some(&walked), get(&record, "nodes"), "{line}");
                parsed += 1;
            }
        }
    }
    eprintln!("pg_native: {parsed} parsed and {refused} refused equal");
    assert!(parsed > 0 && refused > 0);
}
