//! The verifier's `_same_order_expression` against the oracle: every ordered pair of the select
//! items of parsed queries (`tools/emit3/dump_order_expressions.py`, oracle 191f0eed).

use pietto_ast::ast_nodes::Definition;
use pietto_emit::_project::project_sql_emission_verification::_same_order_expression;
use pietto_syntax::parser_api::parse_source;
use pyvalue::PyStr;
use pyvalue::json::Value;
use pyvalue::json_read::{Hooks, loads};

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    let Value::Object(pairs) = value else {
        panic!("object")
    };
    let found = pairs
        .iter()
        .find(|(k, _)| matches!(k, pyvalue::json::Key::Str(s) if s.as_str() == Some(key)))
        .map(|(_, v)| v);
    match found {
        Some(Value::Str(s)) => s.as_str().expect("UTF-8"),
        _ => panic!("{key}"),
    }
}

#[test]
fn same_order_expression_matches_the_oracle() {
    let data = include_str!("fixtures/order_expressions.jsonl");
    let (mut equal, mut cells) = (0, 0);
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("record");
        let source = field(&record, "source");
        let parsed = parse_source(source, None);
        assert!(parsed.diagnostics.is_empty(), "{source}");
        let ast = &parsed.nodes;
        let script = ast.get(parsed.ast.expect("a script"));
        let Some(Definition::QueryDef(query)) = script.definitions.last().copied() else {
            panic!("a query")
        };
        let expressions: Vec<_> = ast
            .get(query)
            .select_items
            .iter()
            .map(|item| ast.get(*item).expression)
            .collect();
        let mut found = String::new();
        for left in &expressions {
            for right in &expressions {
                found.push(match _same_order_expression(ast, *left, *right) {
                    Ok(true) => 'T',
                    Ok(false) => 'F',
                    Err(_) => 'E',
                });
            }
        }
        let expected = field(&record, "matrix");
        cells += expected.len();
        equal += found
            .chars()
            .zip(expected.chars())
            .filter(|(a, b)| a == b)
            .count();
        assert_eq!(found.len(), expected.len(), "{source}");
    }
    eprintln!("order_expressions: {equal} / {cells} equal");
    assert_eq!(equal, cells);
}

/// The places of a number are part of its type, so numbers with other digits are other expressions.
#[test]
fn numbers_with_other_digits_are_other_order_expressions() {
    use pietto_plan::_project::project_sql_plan_results as builder;

    let parsed = parse_source(
        "query q:\n    from t\n    select:\n        a = x + 0.10\n        b = x + 0.10\n        c = x + 0.1\n",
        None,
    );
    let ast = &parsed.nodes;
    let Some(Definition::QueryDef(query)) = ast
        .get(parsed.ast.expect("a script"))
        .definitions
        .last()
        .copied()
    else {
        panic!("a query")
    };
    let items = &ast.get(query).select_items;
    let [a, b, c] = [0, 1, 2].map(|at| ast.get(items[at]).expression);
    for (other, same) in [(b, true), (c, false)] {
        assert_eq!(_same_order_expression(ast, a, other).ok(), Some(same));
        assert_eq!(
            builder::_same_order_expression(ast, a, other).ok(),
            Some(same)
        );
    }
}
