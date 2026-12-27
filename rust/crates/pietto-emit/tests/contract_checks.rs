//! `_project.project_sql_emission_contract`'s pure checks against the oracle: the records of
//! `tools/emit/dump_contract_checks.py` (oracle 191f0eed), `{"f", "a", "r", "e"}` per call.
//! `PIETTO_CONTRACT_CHECKS=<file>` runs another dump instead of the fixture.

use std::sync::Arc;

use indexmap::IndexMap;
use pietto_emit::_project::project_sql_emission_contract as c;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn get<'a>(value: &'a Value, name: &str) -> &'a Value {
    let Value::Object(items) = value else {
        panic!("not an object")
    };
    &items
        .iter()
        .find(|(k, _)| *k == Key::Str(PyStr::from(name)))
        .expect(name)
        .1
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

fn os(value: &Value) -> Option<String> {
    (!matches!(value, Value::Null)).then(|| s(value))
}

fn bytes(value: &Value) -> Vec<u8> {
    arr(value)
        .iter()
        .map(|b| match b {
            Value::Int(int) => int.decimal_unlimited().parse().expect("a byte"),
            other => panic!("not a byte: {other:?}"),
        })
        .collect()
}

fn errors_of(errors: &[Arc<c::InputError>]) -> Vec<(String, String, Option<String>)> {
    errors
        .iter()
        .map(|e| {
            (
                e.kind.clone(),
                e.message.as_str().unwrap().to_owned(),
                e.path.as_ref().map(|p| p.as_str().unwrap().to_owned()),
            )
        })
        .collect()
}

#[test]
fn contract_checks_match_oracle() {
    let path = std::env::var("PIETTO_CONTRACT_CHECKS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/contract_checks.jsonl"
        )
        .to_owned()
    });
    let text = std::fs::read_to_string(&path).expect("cases");
    let mut owners: IndexMap<(PyStr, String), Vec<i64>> = IndexMap::new();
    owners.insert(("m/a".into(), "s1".into()), vec![1]);
    owners.insert(("m/a".into(), "s2".into()), vec![2]);
    owners.insert(("m/b".into(), "s1".into()), vec![3, 4]);
    for i in 0..12 {
        owners.insert(("m/c".into(), format!("n{i:02}")), vec![10 + i]);
    }
    let mut calls = 0;
    for (line_no, line) in text.lines().enumerate() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("a record");
        let (f, a, r) = (
            s(get(&record, "f")),
            arr(get(&record, "a")),
            get(&record, "r"),
        );
        let at = format!("line {} ({f})", line_no + 1);
        let mut errors = Vec::new();
        match f.as_str() {
            "_object" => {
                let keys: Vec<String> = arr(&a[1]).iter().map(s).collect();
                let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
                let path = os(&a[2]);
                let got = c::_object(&a[0], &keys, path.as_deref(), &mut errors).is_some();
                assert_eq!(got, matches!(r, Value::Bool(true)), "{at}");
            }
            "_selector" => {
                let got = c::_selector(&a[0], "sources/1/selector", &mut errors, &owners);
                let want = match r {
                    Value::Null => None,
                    Value::Int(int) => Some(int.decimal_unlimited().parse::<i64>().expect("id")),
                    other => panic!("{other:?}"),
                };
                assert_eq!(got, want, "{at}");
            }
            "_domain" => {
                let got = c::_domain(&a[0], "p/domain", &mut errors);
                assert_eq!(got, matches!(r, Value::Bool(true)), "{at}");
            }
            "_representation" => {
                // Whether it holds is whether it has no error, which the end compares.
                assert_eq!(
                    c::_representation(&a[0], "p", &mut errors),
                    errors.is_empty(),
                    "{at}"
                );
            }
            "premise" => {
                c::validate_resolved_premise(&a[0], &s(&a[1]), &a[2], "environment/0", &mut errors);
            }
            "listing" => {
                let names: Vec<String> = arr(&a[0]).iter().map(s).collect();
                let got = c::bounded_listing(names.iter().map(PyStr::from));
                assert_eq!(got.as_str().unwrap(), s(r), "{at}");
            }
            "read" => {
                let got = c::read_contract(&bytes(&a[0]));
                let r = arr(r);
                match s(&r[0]).as_str() {
                    "ok" => assert_eq!(got.map(|(_, b)| b), Ok(bytes(&r[1])), "{at}"),
                    _ => assert_eq!(got.map(|(_, b)| b), Err(s(&r[1])), "{at}"),
                }
            }
            _ => {
                let got = c::canonical(&a[0]).ok();
                let r = arr(r);
                let want = (s(&r[0]) == "ok").then(|| bytes(&r[1]));
                assert_eq!(got, want, "{at}");
            }
        }
        // It refused a time of fewer than six decimal places.
        let places = |storage: &Value| {
            let Value::Object(items) = storage else {
                return false;
            };
            items.iter().any(|(key, value)| {
                matches!(key, Key::Str(key) if key.as_str() == Some("fractional_seconds"))
                    && matches!(value, Value::Int(places)
                        if ["0", "1", "2", "3", "4", "5"].contains(&&*places.decimal_unlimited()))
            })
        };
        let narrow = f == "_representation"
            && matches!(&a[0], Value::Object(items) if items.iter().any(|(_, storage)| places(storage)));
        let want: Vec<(String, String, Option<String>)> = arr(get(&record, "e"))
            .iter()
            .map(|e| {
                let e = arr(e);
                // The input oracle predates binary and JSON source fields.
                let message = s(&e[1])
                    .replace("finite_float, date.", "finite_float, date, bytes, json, instant, enum.")
                    .replace("pg_date, my_date.", "pg_date, my_date, pg_bytea, pg_json, pg_jsonb, my_blob, my_varbinary, my_json, pg_varchar, pg_char, my_char, my_text, pg_timestamptz, my_timestamp, pg_enum, my_enum, my_tinyint, my_mediumint, my_utinyint, my_usmallint, my_umediumint, my_uint, my_ubigint, my_year.");
                (s(&e[0]), message, os(&e[2]))
            })
            .filter(|(_, message, path)| {
                !(narrow
                    && path.as_deref() == Some("p/storage")
                    && message == "Invalid emission contract structure.")
            })
            .collect();
        assert_eq!(errors_of(&errors), want, "errors, {at}");
        calls += 1;
    }
    eprintln!("contract_checks: {calls} calls equal");
    assert!(calls > 0);
}
