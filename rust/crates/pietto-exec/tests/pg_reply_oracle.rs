//! `_project.project_postgres_source_assurance_verification.verify_native_reply` and
//! `project_refinement_enumeration.atom` and `_size` against the oracle: the cases of
//! `tools/exec2/dump_pg_reply.py` (oracle 191f0eed). `PIETTO_PG_REPLY=<file>` runs another dump.

use std::path::PathBuf;
use std::sync::Arc;

use pietto_exec::_project::project_execution_postgres::PostgresCatalogReply;
use pietto_exec::_project::project_execution_postgres_adbc_native::NativeReply;
use pietto_exec::_project::project_postgres_source_assurance::CatalogNative;
use pietto_exec::_project::project_postgres_source_assurance_verification::{
    VerifyError, verify_native_reply,
};
use pietto_exec::_project::project_refinement_enumeration::{_size, atom};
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

#[test]
fn native_replies_and_atoms_match_the_oracle() {
    let path = std::env::var("PIETTO_PG_REPLY").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pg_reply.jsonl"),
        PathBuf::from,
    );
    let data = std::fs::read_to_string(path).expect("fixture");
    let (mut replies, mut atoms, mut sizes) = (0, 0, 0);
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        if has(&record, "atom") {
            let pair = arr(get(&record, "atom"));
            let (a, b) = (
                atom(&cell(&pair[0])).expect("a carrier"),
                atom(&cell(&pair[1])).expect("a carrier"),
            );
            assert_eq!(Value::Bool(a == b), *get(&record, "eq"), "{line}");
            atoms += 1;
            continue;
        }
        if has(&record, "size") {
            let call = arr(get(&record, "size"));
            let found = match _size(&cell(&call[0]), n(&call[1])) {
                Ok(size) => format!("ok {size}"),
                Err(error) => format!("err ValueError {}", error.0),
            };
            let out = arr(get(&record, "out"));
            let expected = match s(&out[0]).as_str() {
                "ok" => format!("ok {}", n(&out[1])),
                _ => format!("err {} {}", s(&out[1]), s(&out[2])),
            };
            assert_eq!(found, expected, "{line}");
            sizes += 1;
            continue;
        }
        let reply = get(&record, "reply");
        let (sql, args, found_rows, terminal) = (
            s(get(reply, "sql")).into_bytes(),
            row(get(reply, "args")),
            rows(get(reply, "rows")),
            s(get(reply, "terminal")),
        );
        let native = if matches!(get(&record, "native"), Value::Bool(true)) {
            CatalogNative::Native(Arc::new(NativeReply {
                sql,
                arguments: args,
                rows: found_rows,
                terminal,
            }))
        } else {
            CatalogNative::Catalog(Arc::new(PostgresCatalogReply {
                owner: Default::default(),
                connection: Default::default(),
                sql,
                arguments: args,
                metadata: arr(get(reply, "metadata"))
                    .iter()
                    .map(|m| {
                        let m = arr(m);
                        (n(&m[0]), s(&m[1]), n(&m[2]))
                    })
                    .collect(),
                rows: found_rows,
                status: s(get(reply, "status")).chars().map(|c| c as u8).collect(),
                terminal,
            }))
        };
        let call = get(&record, "call");
        let found = verify_native_reply(
            &native,
            &s(get(call, "sql")),
            &row(get(call, "args")),
            &rows(get(call, "rows")),
        );
        let expected = get(&record, "out");
        match found {
            Ok(()) => assert_eq!(expected, &Value::Null, "{line}"),
            Err(VerifyError::Execution(error)) => {
                assert_eq!(s(get(expected, "err")), error.0, "{line}")
            }
            Err(VerifyError::Value(error)) => {
                assert_eq!(s(get(expected, "value")), error.0, "{line}")
            }
            Err(other) => panic!("{other:?}: {line}"),
        }
        replies += 1;
    }
    eprintln!("pg_reply: {replies} replies, {atoms} atom pairs and {sizes} sizes equal");
    assert!(replies > 0 && atoms > 0 && sizes > 0);
}

#[test]
fn a_lone_surrogate_fails_to_encode_after_the_length_check() {
    let text = PyValue::Str(PyStr::from_code_points([0x61, 0xD800]).expect("code points"));
    assert_eq!(
        _size(&text, 1).expect_err("long").0,
        "REFINEMENT_RESOURCE_LIMIT"
    );
    assert_eq!(
        _size(&text, 2).expect_err("surrogate").0,
        "UnicodeEncodeError"
    );
}
