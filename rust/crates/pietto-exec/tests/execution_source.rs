//! `_project.project_execution_source.identifier` against the oracle: the cases of
//! `tools/exec1/dump_identifier.py` (oracle 191f0eed), also through `ExecArtifactPort`; MySQL
//! counts characters where the oracle counted bytes, so its names of up to 64 characters pass.

use pietto_compiled::ports::ExecArtifactPort;
use pietto_exec::_project::project_execution_source::identifier;
use pietto_exec::ports::ExecArtifactPortImpl;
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
        .expect("key")
        .1
}

#[test]
fn identifier_matches_the_oracle() {
    let data = include_str!("fixtures/identifier.jsonl");
    let mut total = 0;
    for raw in data.lines() {
        let case = loads(&PyStr::from(raw), &mut Hooks::default()).expect("JSON");
        let Value::Array(points) = get(&case, "value") else {
            panic!("value")
        };
        let value: String = points
            .iter()
            .map(|p| match p {
                Value::Int(i) => {
                    char::from_u32(i.decimal_unlimited().parse().expect("u32")).expect("char")
                }
                _ => panic!("code point"),
            })
            .collect();
        let Value::Str(family) = get(&case, "family") else {
            panic!("family")
        };
        let family = family.as_str().expect("UTF-8");
        let expected = match get(&case, "out") {
            Value::Null => Err("SOURCE_IDENTIFIER".to_owned()),
            Value::Str(s) => Ok(s.as_str().expect("UTF-8").to_owned()),
            other => panic!("out {other:?}"),
        };
        assert_eq!(
            identifier(&value, family).map_err(|e| e.0),
            expected,
            "{raw}"
        );
        assert_eq!(
            ExecArtifactPortImpl.identifier(&value, family),
            expected,
            "{raw}"
        );
        total += 1;
    }
    eprintln!("identifier: {total}/{total} oracle cases equal");
}
