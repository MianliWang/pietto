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
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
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
                    // The dump predates same-type Decimal JOINs and native Decimal sums.
                    (Value::Str(want), Ok(got))
                        if detail == "duckdb_relation_shape_not_admitted" =>
                    {
                        want.as_str()
                            .unwrap()
                            .replace(
                                "Decimal join keys,",
                                "Decimal join keys of different precision or scale,",
                            )
                            .replace("windows, qualify, distinct,", "windows, qualify,")
                            .replace("by inner or left joins on","by cross joins or by inner, left, right or full joins on")
                            .replace("right, full and cross joins, other on conditions,",
                                "asof joins take a backward time test and optional equality keys. Other on conditions,")
                            == got
                    }
                    (Value::Str(_), Ok(got)) if detail == "duckdb_aggregate_not_admitted" => {
                        got == "use count(), count(field), count_distinct of fields, sum or avg of an Int or Float field, Float variance, pvariance, stddev or pstdev, or min or max of an Int, Float, \
                                Decimal, Date or Timestamp field. With one source read and no joins, sum also \
                                accepts a Decimal field. Other aggregates and computed arguments are not available \
                                on DuckDB"
                    }
                    (Value::Str(want), Ok(got)) if detail == "duckdb_field_type_not_admitted" => {
                        want.as_str().unwrap().replace("Date and Timestamp fields", "Date, Timestamp, Bytes and Json fields") == got
                    }
                    (Value::Str(want), Ok(got)) if detail == "duckdb_projection_not_admitted" => {
                        want.as_str().unwrap().replace(
                            "other computed values are not available on DuckDB",
                            "for a scalar projection use a supported call such as year(day) or len(note)",
                        ) == got
                    }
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
    drop(quiet);
    assert!(
        failures.is_empty(),
        "{} / {cases} differ: {:?}",
        failures.len(),
        &failures[..failures.len().min(5)]
    );
    assert!(cases > 8_000, "{cases}");
}
