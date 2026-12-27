//! Differential test of the VALUES cell laws against the oracle dump
//! (`tools/emit2/dump_values.py`): column realizations, cell tokens and series row counts.

use std::panic::{AssertUnwindSafe, catch_unwind};

use pietto_emit::_project::project_sql_emission_rows::{Dict, Realization};
use pietto_emit::_project::project_sql_emission_values as values;
use pietto_emit::py::BoolOrStr;
use pietto_plan::_project::project_sql_emission_parameters::PyValue;
use pyvalue::json::{Key, Value};
use pyvalue::{PyInt, PyStr};

fn s(text: &str) -> Value {
    Value::Str(PyStr::from(text))
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(s) => s.as_str().unwrap().to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not a list: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(n) => n.decimal_unlimited().parse().unwrap(),
        other => panic!("not an int: {other:?}"),
    }
}

fn cell(value: &Value) -> PyValue {
    let parts = items(value);
    match text(&parts[0]).as_str() {
        "n" => PyValue::None,
        "b" => PyValue::Bool(matches!(parts[1], Value::Bool(true))),
        "i" => {
            let t = text(&parts[1]);
            let (negative, digits) = t
                .strip_prefix('-')
                .map_or((false, t.as_str()), |d| (true, d));
            PyValue::Int(PyInt::from_decimal(negative, digits).unwrap())
        }
        "f" => PyValue::Float(text(&parts[1]).parse().unwrap()),
        _ => PyValue::Str(PyStr::from(text(&parts[1]).as_str())),
    }
}

fn encode_dict(d: &Dict) -> Value {
    Value::Object(
        d.iter()
            .map(|(k, v)| (Key::Str(PyStr::from(k.as_str())), v.clone()))
            .collect(),
    )
}

fn encode(r: Option<&Realization>) -> Value {
    let Some(r) = r else { return Value::Null };
    let pair = |(a, b): (i64, i64)| {
        Value::Array(vec![Value::Int(PyInt::from(a)), Value::Int(PyInt::from(b))])
    };
    let key = |k: &str| Key::Str(PyStr::from(k));
    Value::Object(vec![
        (key("tag"), s(&r.tag)),
        (key("storage"), encode_dict(&r.storage)),
        (
            key("nullable"),
            match &r.nullable {
                BoolOrStr::Bool(b) => Value::Bool(*b),
                BoolOrStr::Str(t) => s(t),
            },
        ),
        (key("domain"), encode_dict(&r.domain)),
        (key("proven"), r.proven_int_range.map_or(Value::Null, pair)),
        (key("binding"), Value::Bool(r.binding)),
        (
            key("obligation"),
            r.obligation.as_deref().map_or(Value::Null, s),
        ),
    ])
}

#[test]
fn values_cell_laws_match_the_oracle() {
    let data = include_str!("fixtures/values.vectors");
    let mut cases = 0;
    for raw in data.lines() {
        let line =
            pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default())
                .unwrap();
        let (name, args, want) = (
            text(&items(&line)[0]),
            items(&items(&line)[1]),
            &items(&line)[2],
        );
        let quiet = crate::thread_hook::thread_panic_hook(|_| {});
        let got = catch_unwind(AssertUnwindSafe(|| match name.as_str() {
            "column_realization" => {
                let cells: Vec<PyValue> = items(&args[2]).iter().map(cell).collect();
                let nullable = matches!(args[1], Value::Bool(true));
                encode(
                    values::column_realization(
                        &text(&args[0]),
                        None,
                        nullable,
                        &cells,
                        &text(&args[3]),
                    )
                    .as_deref(),
                )
            }
            "cell_token" => s(&values::cell_token(
                &text(&args[0]),
                &cell(&args[1]),
                &text(&args[2]),
            )),
            "series_rows" => {
                let n = values::series_rows(int(&args[0]), int(&args[1]), int(&args[2]));
                Value::Int(PyInt::from(n))
            }
            other => panic!("unknown fn {other}"),
        }));
        drop(quiet);
        let raised = matches!(want, Value::Object(pairs) if pairs.len() == 1 && matches!(&pairs[0].0, Key::Str(k) if k.as_str() == Some("raise")));
        match got {
            Ok(got) => assert!(!raised && got == *want, "{raw}\n got {got:?}"),
            Err(_) => assert!(raised, "{raw}\n panicked"),
        }
        cases += 1;
    }
    assert!(cases > 500, "{cases}");
}
