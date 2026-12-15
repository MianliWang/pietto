//! Differential test of the representation and premise laws of `project_sql_emission_ast`
//! against the oracle dump (`tools/emit2/dump_premises.py`).
#![allow(clippy::arc_with_non_send_sync)] // plan objects are single-threaded fixtures here

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use pietto_emit::_project::project_sql_emission_ast as ast;
use pietto_emit::_project::project_sql_emission_contract::{Premise, PremiseScope};
use pietto_emit::py::BoolOrStr;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};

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

fn loads(raw: &str) -> Value {
    pyvalue::json_read::loads(&PyStr::from(raw), &mut pyvalue::json_read::Hooks::default()).unwrap()
}

fn premises(value: &Value) -> Vec<Arc<Premise>> {
    items(value)
        .iter()
        .enumerate()
        .map(|(position, pair)| {
            Arc::new(Premise {
                position: position as i64,
                key: text(&items(pair)[0]),
                scope: PremiseScope::Statement,
                value: text(&items(pair)[1]).into_bytes(),
            })
        })
        .collect()
}

fn problem(pair: &(String, String)) -> Value {
    Value::Array(vec![
        Value::Str(PyStr::from(pair.0.as_str())),
        Value::Str(PyStr::from(pair.1.as_str())),
    ])
}

fn problems(list: Vec<(String, String)>) -> Value {
    Value::Array(list.iter().map(problem).collect())
}

#[test]
fn representation_and_premise_laws_match_the_oracle() {
    let data = include_str!("fixtures/premises.vectors");
    let mut cases = 0;
    for raw in data.lines() {
        let line = loads(raw);
        let (name, args, want) = (
            text(&items(&line)[0]),
            items(&items(&line)[1]),
            &items(&line)[2],
        );
        // The reference applied MySQL's scale ceiling to PostgreSQL too.
        // The adjacent domain mismatch (scale 32) must still be refused.
        let want = if name == "resolved_representation_problem"
            && text(&args[3]) == "postgres"
            && args[4] == loads("[40,31]")
            && loads(&text(&args[2]))
                == loads(
                    r#"{"storage":{"kind":"pg_numeric","precision":40,"scale":31},"nullable":"unknown","domain":{"kind":"decimal","precision":40,"scale":31}}"#,
                ) {
            &Value::Null
        } else {
            want
        };
        let quiet = crate::thread_hook::thread_panic_hook(|_| {});
        let got = catch_unwind(AssertUnwindSafe(|| match name.as_str() {
            "resolved_representation_problem" => {
                let nullability = match &args[1] {
                    Value::Bool(b) => BoolOrStr::Bool(*b),
                    other => BoolOrStr::Str(text(other)),
                };
                let decimal = match &args[4] {
                    Value::Null => None,
                    pair => {
                        let n = |v: &Value| match v {
                            Value::Int(n) => n.decimal_unlimited().parse::<i64>().unwrap(),
                            other => panic!("{other:?}"),
                        };
                        Some((n(&items(pair)[0]), n(&items(pair)[1])))
                    }
                };
                ast::resolved_representation_problem(
                    &text(&args[0]),
                    &nullability,
                    &loads(&text(&args[2])),
                    &text(&args[3]),
                    decimal,
                )
                .as_ref()
                .map_or(Value::Null, problem)
            }
            "operator_premise_problems" => problems(ast::operator_premise_problems(
                &premises(&args[0]),
                &text(&args[1]),
                matches!(args[2], Value::Bool(true)),
            )),
            "naming_premise_problems" => problems(ast::naming_premise_problems(
                &premises(&args[0]),
                &text(&args[1]),
            )),
            "source_premise_problems" => problems(ast::source_premise_problems(
                &premises(&args[0]),
                &text(&args[1]),
            )),
            "field_premise_problems" => problems(ast::field_premise_problems(
                &premises(&args[0]),
                text(&args[1]).as_bytes(),
            )),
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
    assert!(cases > 20_000, "{cases}");
}
