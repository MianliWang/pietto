//! Differential test of the DuckDB emission table laws against the oracle dump
//! (`tools/emit2/dump_duckdb_laws.py`): `suggestion` (raises included), `_fits`, `_NUMBER`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_emit::_project::project_duckdb_emission as duck;
use pyvalue::PyStr;
use pyvalue::json::Value;

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().unwrap().to_owned()),
        Value::Null => None,
        other => panic!("not a str: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

#[test]
fn duckdb_table_laws_match_the_oracle() {
    let data = include_str!("fixtures/duckdb_laws.vectors");
    let (mut cases, mut failures) = (0, Vec::new());
    let loud = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for raw in data.lines() {
        let line =
            pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
                .unwrap();
        let line = items(&line);
        cases += 1;
        let equal = match text(&line[0]).unwrap().as_str() {
            "suggestion" => {
                let (code, detail) = (text(&line[1]).unwrap(), text(&line[2]).unwrap());
                let got = catch_unwind(AssertUnwindSafe(|| duck::suggestion(&code, &detail)));
                match (&line[3], got) {
                    (Value::Str(want), Ok(got)) => want.as_str() == Some(got.as_str()),
                    (Value::Object(_), Err(_)) => true,
                    _ => false,
                }
            }
            "fits" => {
                let name = text(&line[1]);
                let decimal = match &line[3] {
                    Value::Null => None,
                    pair => Some((int(&items(pair)[0]), int(&items(pair)[1]))),
                };
                duck::_fits(name.as_deref(), &line[2], decimal)
                    == matches!(line[4], Value::Bool(true))
            }
            "number" => {
                duck::_NUMBER(&text(&line[1]).unwrap()) == matches!(line[2], Value::Bool(true))
            }
            other => panic!("unknown vector {other}"),
        };
        if !equal {
            failures.push(raw.to_owned());
        }
    }
    std::panic::set_hook(loud);
    assert!(
        failures.is_empty(),
        "{} / {cases} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
    assert!(cases > 8_000, "{cases}");
}
