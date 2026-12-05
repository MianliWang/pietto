//! Lane pcore4's `project_joined_aggregation` value algebra (`expression_values`,
//! `operation_values`, bounds and `_held`) against the oracle on random node tables:
//!
//! PIETTO_PCORE4_EXPRESSION_VALUES=<dump_expression_values.py OUT.jsonl> \
//!   cargo test -p pietto-project-core --test pcore4_expression_values -- --ignored

use std::collections::{BTreeSet, HashMap};

use pietto_project_core::_project::project_joined_aggregation::{
    _held, Atom, IntConst, Literal, Shape, Values, expression_values,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn field<'v>(value: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not an array: {other:?}"),
    }
}

fn int(value: &Value) -> i64 {
    match value {
        Value::Int(value) => value.decimal_unlimited().parse().expect("an int"),
        other => panic!("not an int: {other:?}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(value) => value.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn atom(value: &Value) -> Atom {
    match value {
        Value::Bool(value) => Atom::Bool(*value),
        Value::Str(_) if text(value) == "null" => Atom::Null,
        Value::Str(_) if text(value) == "value" => Atom::Value,
        Value::Object(_) => Atom::Int(IntConst::from_decimal(&text(
            field(value, "int").expect("an int atom"),
        ))),
        other => panic!("not an atom: {other:?}"),
    }
}

fn values(value: &Value) -> Values {
    items(value).iter().map(atom).collect()
}

const ROLES: [&str; 11] = [
    "not",
    "binary",
    "null_test",
    "comparison",
    "between",
    "membership",
    "conditional",
    "scalar_call",
    "unary",
    "cast",
    "other",
];

fn shape(node: &Value) -> Shape<usize> {
    if let Some(leaf) = field(node, "leaf") {
        let key = field(node, "key").expect("a key");
        let key = match key {
            Value::Null => None,
            key => Some((int(&items(key)[0]) as usize, int(&items(key)[1]))),
        };
        return Shape::Leaf(values(leaf), key);
    }
    if let Some(literal) = field(node, "literal") {
        return Shape::Literal(match literal {
            Value::Null => Literal::None,
            Value::Bool(value) => Literal::Bool(*value),
            Value::Object(_) => Literal::Int(IntConst::from_decimal(&text(
                field(literal, "int").expect("an int literal"),
            ))),
            _ => Literal::Other,
        });
    }
    if let Some(child) = field(node, "pass") {
        return Shape::Pass(int(child) as usize);
    }
    if let Some(operation) = field(node, "operation") {
        let parts = items(operation);
        let role = text(&parts[0]);
        let role = ROLES.iter().find(|item| **item == role).expect("a role");
        let children = items(&parts[2])
            .iter()
            .map(|child| int(child) as usize)
            .collect();
        return Shape::Operation(role, text(&parts[1]), children);
    }
    Shape::Unknown
}

#[test]
#[ignore = "needs PIETTO_PCORE4_EXPRESSION_VALUES (an oracle dump)"]
fn expression_values_match_the_oracle() {
    let path = std::env::var("PIETTO_PCORE4_EXPRESSION_VALUES").expect("the dump path");
    let dump = std::fs::read_to_string(path).expect("the dump");
    let (mut equal, mut total) = (0, 0);
    for line in dump.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        assert!(
            field(&record, "error").is_none(),
            "an oracle error case: {line}"
        );
        let shapes: Vec<Shape<usize>> = items(field(&record, "nodes").expect("nodes"))
            .iter()
            .map(shape)
            .collect();
        let root = int(field(&record, "root").expect("a root")) as usize;
        let mut memo = HashMap::new();
        let actual = expression_values(&root, &mut |node: &usize| shapes[*node].clone(), &mut memo);
        let held: BTreeSet<(usize, i64)> = _held(&[memo[&root].clone()]).into_iter().collect();
        let expected = values(field(&record, "values").expect("values"));
        let expected_held: BTreeSet<(usize, i64)> = items(field(&record, "held").expect("held"))
            .iter()
            .map(|key| (int(&items(key)[0]) as usize, int(&items(key)[1])))
            .collect();
        total += 1;
        if actual == expected && held == expected_held {
            equal += 1;
        } else if total - equal <= 5 {
            eprintln!("DIFF {line}\n  rust {actual:?} held {held:?}");
        }
    }
    eprintln!("expression_values: {equal}/{total} equal");
    assert_eq!(equal, total);
}
