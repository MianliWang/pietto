//! `_project.project_postgres_source_assurance_verification.verify_catalog` against the oracle:
//! the cases of `tools/exec2/dump_pg_catalog.py` (oracle 191f0eed) over the oracle's base-table
//! catalog and its captured PG18 nested-view qualification, as ADBC or Psycopg evidence, and
//! their damages. `PIETTO_PG_CATALOG=<file>` runs another dump.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_execution_postgres::PostgresCatalogReply;
use pietto_exec::_project::project_execution_postgres_adbc_native::NativeReply;
use pietto_exec::_project::project_postgres_source_assurance::{CatalogNative, CatalogReply};
use pietto_exec::_project::project_postgres_source_assurance_verification::{
    VerifyError, verify_catalog,
};
use pietto_plan::_project::project_sql_emission_parameters::{
    Date, Datetime, DecimalValue, PyValue,
};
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

fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(pairs) if pairs.iter().any(|(key, _)| *key == Key::Str(PyStr::from(name))))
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

fn n(value: &Value) -> i64 {
    let Value::Int(found) = value else {
        panic!("not an int: {value:?}")
    };
    found.decimal_unlimited().parse().expect("an i64")
}

/// A tagged carrier value (`dump_pg_reply.tag`).
fn cell(value: &Value) -> PyValue {
    let items = arr(value);
    match s(&items[0]).as_str() {
        "bool" => PyValue::Bool(matches!(items[1], Value::Bool(true))),
        "int" => PyValue::Int(PyInt::parse(&PyStr::from(s(&items[1]).as_str())).expect("int")),
        "float" => PyValue::Float(
            pyvalue::float::fromhex(&PyStr::from(s(&items[1]).as_str())).expect("hex"),
        ),
        "str" => PyValue::Str(PyStr::from(s(&items[1]).as_str())),
        "none" => PyValue::None,
        "decimal" => {
            let text = s(&items[1]);
            let negative = text.starts_with('-');
            let body = text.trim_start_matches('-');
            PyValue::Decimal(if body == "Infinity" {
                DecimalValue::Infinite { negative }
            } else if let Some(payload) = body.strip_prefix("sNaN") {
                DecimalValue::NaN {
                    negative,
                    signaling: true,
                    payload: payload.to_owned(),
                }
            } else if let Some(payload) = body.strip_prefix("NaN") {
                DecimalValue::NaN {
                    negative,
                    signaling: false,
                    payload: payload.to_owned(),
                }
            } else {
                DecimalValue::Finite(
                    pyvalue::decimal::PyDecimal::from_literal(&text).expect("decimal"),
                )
            })
        }
        "date" => {
            let d = arr(&items[1]);
            PyValue::Date(
                Date::new(n(&d[0]) as i32, n(&d[1]) as u32, n(&d[2]) as u32).expect("date"),
            )
        }
        "datetime" => {
            let d = arr(&items[1]);
            PyValue::Datetime(Datetime {
                date: Date::new(n(&d[0]) as i32, n(&d[1]) as u32, n(&d[2]) as u32).expect("date"),
                hour: n(&d[3]) as u32,
                minute: n(&d[4]) as u32,
                second: n(&d[5]) as u32,
                microsecond: n(&d[6]) as u32,
                utcoffset: match &d[7] {
                    Value::Null => None,
                    other => Some(n(other)),
                },
            })
        }
        "uuid" => PyValue::Uuid(u128::from_str_radix(&s(&items[1]), 16).expect("uuid")),
        other => panic!("unknown tag {other}"),
    }
}

fn row(value: &Value) -> Vec<PyValue> {
    arr(value).iter().map(cell).collect()
}

fn rows(value: &Value) -> Vec<Vec<PyValue>> {
    arr(value).iter().map(row).collect()
}

fn native(doc: &Value) -> CatalogNative {
    let (sql, arguments, rows, terminal) = (
        s(get(doc, "sql")).into_bytes(),
        row(get(doc, "args")),
        rows(get(doc, "rows")),
        s(get(doc, "terminal")),
    );
    if !has(doc, "metadata") {
        return CatalogNative::Native(Arc::new(NativeReply {
            sql,
            arguments,
            rows,
            terminal,
        }));
    }
    CatalogNative::Catalog(Arc::new(PostgresCatalogReply {
        owner: Default::default(),
        connection: Default::default(),
        sql,
        arguments,
        metadata: arr(get(doc, "metadata"))
            .iter()
            .map(|m| {
                let m = arr(m);
                (n(&m[0]), s(&m[1]), n(&m[2]))
            })
            .collect(),
        rows,
        status: s(get(doc, "status")).chars().map(|c| c as u8).collect(),
        terminal,
    }))
}

fn tagged(value: &PyValue) -> Value {
    let pair = |t: &str, v: Value| Value::Array(vec![Value::Str(PyStr::from(t)), v]);
    match value {
        PyValue::Bool(b) => pair("bool", Value::Bool(*b)),
        PyValue::Int(i) => pair(
            "int",
            Value::Str(PyStr::from(i.decimal_unlimited().as_str())),
        ),
        PyValue::Float(f) => pair(
            "float",
            Value::Str(PyStr::from(pyvalue::float::hex(*f).as_str())),
        ),
        PyValue::Str(t) => pair("str", Value::Str(t.clone())),
        PyValue::None => Value::Array(vec![Value::Str(PyStr::from("none"))]),
        other => panic!("untagged {other:?}"),
    }
}

#[test]
fn verify_catalog_matches_the_oracle() {
    let path = std::env::var("PIETTO_PG_CATALOG").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pg_catalog.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let (mut accepted, mut refused) = (0, 0);
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let roots: Vec<(String, String)> = arr(get(&record, "roots"))
            .iter()
            .map(|r| (s(&arr(r)[0]), s(&arr(r)[1])))
            .collect();
        let replies: Vec<CatalogReply> = arr(get(&record, "replies"))
            .iter()
            .map(|r| CatalogReply {
                kind: s(get(r, "kind")),
                arguments: row(get(r, "args")),
                rows: rows(get(r, "rows")),
                native: native(get(r, "native")),
            })
            .collect();
        let schemas: Vec<String> = arr(get(&record, "schemas")).iter().map(s).collect();
        let raw = native(get(&record, "raw"));
        let found = verify_catalog(
            &roots,
            &row(get(&record, "oids")),
            &replies,
            &row(get(&record, "context")),
            &schemas,
            Some(&raw),
            &[],
            &[],
            &|| Ok(()),
            &mut None,
        );
        let expected = get(&record, "out");
        let label = || line.chars().take(300).collect::<String>();
        match found {
            Ok(closure) => {
                let paths = Value::Array(
                    (closure.paths)
                        .iter()
                        .map(|(path, oid, inh, a, b, c, _)| {
                            Value::Array(vec![
                                Value::Array(path.iter().map(tagged).collect()),
                                tagged(oid),
                                tagged(inh),
                                tagged(a),
                                tagged(b),
                                tagged(c),
                            ])
                        })
                        .collect(),
                );
                // The oracle walked every path to a relation; one read of its definition is enough.
                let mut first: Vec<Value> = Vec::new();
                for path in arr(expected) {
                    if !first.iter().any(|known| arr(known)[1..] == arr(path)[1..]) {
                        first.push(path.clone());
                    }
                }
                assert_eq!(paths, Value::Array(first), "{}", label());
                accepted += 1;
            }
            Err(error) => {
                let got = match error {
                    VerifyError::Execution(e) => ("err", e.0),
                    VerifyError::Value(e) => ("value", e.0),
                    VerifyError::Python(class) => ("exc", class.to_owned()),
                    VerifyError::Ended(raised) => panic!("nothing ends it: {raised:?}"),
                };
                assert!(has(expected, got.0), "{got:?}: {}", label());
                assert_eq!(s(get(expected, got.0)), got.1, "{}", label());
                refused += 1;
            }
        }
    }
    eprintln!("pg_catalog: {accepted} accepted and {refused} refused equal");
    assert!(accepted > 0 && refused > 0);
}
