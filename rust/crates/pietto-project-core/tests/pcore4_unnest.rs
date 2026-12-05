//! Lane pcore4's Unnest use checks against the oracle over the corpus:
//!
//! ```text
//! PIETTO_PCORE4_UNNEST=<dump_unnest_uses.py OUT.jsonl> \
//!     cargo test -p pietto-project-core --test pcore4_unnest -- --ignored --nocapture
//! ```
//!
//! `tools/oracle-dumps/dump_unnest_uses.py` records, per source naming
//! `unnest`, `_unnest_use_diagnostics` of each table, query and block
//! declaration (with `collides` always false and always true) and
//! `_unnest_argument_diagnostic` of each Unnest let; every call is replayed
//! here and its result compared byte for byte.

use std::collections::HashSet;

use indexmap::IndexMap;
use pietto_ast::ast_nodes::{Ast, FieldValue, NodeId, QueryLetDeclaration};
use pietto_ast::codec::decode_document;
use pietto_ast::syntax_admission::Body;
use pietto_project_core::_project::project_relationship_predicates::{
    _unnest_argument_diagnostic, _unnest_use_diagnostics, UnnestDeclaration,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// A decoded document and its encoder's preorder of first visits.
fn decode(text: &str) -> (Ast, Vec<NodeId>) {
    let (ast, root) = decode_document(text).expect("a pietto-ast-1 document");
    let mut order = Vec::new();
    let mut seen = HashSet::new();
    let mut stack = vec![FieldValue::Node(root.expect("a script"))];
    while let Some(item) = stack.pop() {
        match item {
            FieldValue::Leaf => {}
            FieldValue::Tuple(items) => stack.extend(items.into_iter().rev()),
            FieldValue::Node(raw) => {
                if seen.insert(raw) {
                    order.push(raw);
                    stack.extend(ast.fields(raw).into_iter().rev().map(|(_, value)| value));
                }
            }
        }
    }
    (ast, order)
}

fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("not an object: {value:?}")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("no key {name:?}"))
}

fn items(value: &Value) -> &[Value] {
    match value {
        Value::Array(items) => items,
        other => panic!("not an array: {other:?}"),
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(value) => value.as_str().expect("UTF-8").to_owned(),
        other => panic!("not a str: {other:?}"),
    }
}

fn index(value: &Value) -> usize {
    match value {
        Value::Int(value) => value.decimal_unlimited().parse().expect("an index"),
        other => panic!("not an int: {other:?}"),
    }
}

#[test]
#[ignore = "needs PIETTO_PCORE4_UNNEST from tools/oracle-dumps/dump_unnest_uses.py"]
fn unnest_uses_match_the_oracle() {
    let path = std::env::var("PIETTO_PCORE4_UNNEST").expect("PIETTO_PCORE4_UNNEST");
    let data = std::fs::read_to_string(path).expect("the dump");
    let (mut equal, mut total, mut failures) = (0usize, 0usize, Vec::new());
    for line in data.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("JSON");
        let source = text(get(&record, "source"));
        let (ast, order) = decode(&text(get(&record, "doc")));
        let position = |raw: &NodeId| order.iter().position(|item| item == raw).expect("a node");
        for call in items(get(&record, "uses")) {
            let raw = order[index(get(call, "definition"))];
            let declaration = match Body::of(&ast, raw) {
                Some(body) => UnnestDeclaration::Body(body),
                None => UnnestDeclaration::BlockRelationDef(ast.cast(raw).expect("a block")),
            };
            let collides = matches!(get(call, "collides"), Value::Bool(true));
            let (found, reported, refused) =
                _unnest_use_diagnostics(&ast, declaration, &|_| collides, &IndexMap::new());
            let ids = |set: HashSet<NodeId>| {
                let mut ids: Vec<usize> = set.iter().map(position).collect();
                ids.sort_unstable();
                ids
            };
            let actual = (
                found.iter().map(|item| item.repr()).collect::<Vec<_>>(),
                ids(reported),
                ids(refused),
            );
            let expected = (
                items(get(call, "out")).iter().map(text).collect::<Vec<_>>(),
                items(get(call, "reported"))
                    .iter()
                    .map(index)
                    .collect::<Vec<_>>(),
                items(get(call, "refused"))
                    .iter()
                    .map(index)
                    .collect::<Vec<_>>(),
            );
            total += 1;
            if actual == expected {
                equal += 1;
            } else {
                failures.push(format!("{source} uses: {actual:?} != {expected:?}"));
            }
        }
        for call in items(get(&record, "arguments")) {
            let body = Body::of(&ast, order[index(get(call, "body"))]).expect("a body");
            let r#let = ast
                .cast::<QueryLetDeclaration>(order[index(get(call, "let"))])
                .expect("a let");
            let from_clause = match body {
                Body::TableDef(id) => ast.get(id).from_clause.into(),
                Body::QueryDef(id) => ast.get(id).from_clause.into(),
                Body::SelectBody(id) => ast.get(id).from_clause,
            };
            let actual =
                _unnest_argument_diagnostic(&ast, body, r#let, from_clause).map(|item| item.repr());
            let expected = match get(call, "out") {
                Value::Null => None,
                other => Some(text(other)),
            };
            total += 1;
            if actual == expected {
                equal += 1;
            } else {
                failures.push(format!("{source} argument: {actual:?} != {expected:?}"));
            }
        }
    }
    println!("pcore4 unnest: {equal} / {total} equal");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
