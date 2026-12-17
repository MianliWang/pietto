//! Differential test of the representation and premise laws of `project_sql_emission_ast`
//! against the oracle dump (`tools/emit2/dump_premises.py`).
#![allow(clippy::arc_with_non_send_sync)] // plan objects are single-threaded fixtures here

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
        let got = match name.as_str() {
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
        };
        // The historical oracle raised on malformed internal values. Require the
        // matching rejection instead, without catching a panic in the code under test.
        if let Value::Object(pairs) = want {
            let [(Key::Str(key), class)] = pairs.as_slice() else {
                panic!("{raw}")
            };
            assert_eq!(key.as_str(), Some("raise"));
            match (name.as_str(), text(class).as_str()) {
                ("resolved_representation_problem", "AttributeError" | "KeyError") => {
                    assert_eq!(
                        got,
                        loads(r#"["PIE-B1002","physical_storage_or_domain_mismatch"]"#),
                        "{raw}"
                    );
                }
                (route, "JSONDecodeError") => {
                    let detail = match route {
                        "field_premise_problems" => "field_domain_premise_mismatch",
                        "naming_premise_problems" => "identifier_case_declaration_mismatch",
                        "source_premise_problems" => "client_encoding_mismatch",
                        "operator_premise_problems"
                            if premises(&args[0])
                                .iter()
                                .any(|p| p.key == "operator_environment" && p.value == b"{") =>
                        {
                            "operator_environment_declaration_mismatch"
                        }
                        "operator_premise_problems" => "parameter_protocol_declaration_mismatch",
                        _ => panic!("{raw}"),
                    };
                    assert!(
                        items(&got).contains(&problem(&("PIE-B1005".into(), detail.into()))),
                        "{raw}\n got {got:?}"
                    );
                }
                _ => panic!("{raw}"),
            }
        } else {
            assert_eq!(got, *want, "{raw}");
        }
        cases += 1;
    }
    assert!(cases > 20_000, "{cases}");
}

#[test]
fn resource_limits_only_narrow_after_comparing_to_the_route_ceiling() {
    for family in ["postgres", "mysql"] {
        let defaults = ast::resource_limits_of(family, &[]);
        for value in ["9223372036854775808".to_owned(), "9".repeat(101)] {
            let limits = |body: String| {
                Arc::new(Premise {
                    position: 0,
                    key: "resource_limits".into(),
                    scope: PremiseScope::Statement,
                    value: body.into_bytes(),
                })
            };
            let large = limits(format!(
                r#"{{"sql_bytes":{value},"artifact_bytes":{value},"nodes":{value},"parameters":{value},"columns":{value}}}"#
            ));
            assert_eq!(
                ast::resource_limits_of(family, std::slice::from_ref(&large)),
                defaults
            );
            let smaller = limits(r#"{"nodes":1,"parameters":0}"#.to_owned());
            assert_eq!(
                ast::resource_limits_of(family, &[smaller, large]),
                ast::ResourceLimits {
                    nodes: 1,
                    parameters: 0,
                    ..defaults
                }
            );
        }
    }
}
