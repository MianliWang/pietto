//! Differential test of `_authored_data` against the oracle: `tests/fixtures/authored.jsonl`
//! (`tools/qbir/dump_authored.py`) holds, per corpus source, the pietto-ast-1 document and the
//! oracle's `json.dumps(_authored_data(node, "m.pietto", include_occurrence=...))` text (or the
//! exception class) for the root and a few nodes by codec id.

use std::collections::HashSet;

use pietto_ast::ast_nodes::{Ast, FieldValue, NodeId};
use pietto_ast::codec::decode_document;
use pietto_qbir::_project::project_query_block_ir_inspection::_authored_data;
use pyvalue::PyStr;
use pyvalue::json::{self, DumpsOptions, Key, Value};
use pyvalue::json_read::{Hooks, loads};

/// Nodes in the codec's id order (preorder of first visits).
fn preorder(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    fn walk(ast: &Ast, value: &FieldValue, seen: &mut HashSet<NodeId>, out: &mut Vec<NodeId>) {
        match value {
            FieldValue::Node(raw) => visit(ast, *raw, seen, out),
            FieldValue::Tuple(items) => items.iter().for_each(|item| walk(ast, item, seen, out)),
            FieldValue::Leaf => {}
        }
    }
    fn visit(ast: &Ast, raw: NodeId, seen: &mut HashSet<NodeId>, out: &mut Vec<NodeId>) {
        if seen.insert(raw) {
            out.push(raw);
            for (_, value) in ast.fields(raw) {
                walk(ast, &value, seen, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(ast, root, &mut HashSet::new(), &mut out);
    out
}

fn get<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("object")
    };
    pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(k) if k.as_str() == Some(name)))
        .map(|(_, v)| v)
        .expect(name)
}

fn text(value: &Value) -> &str {
    let Value::Str(s) = value else { panic!("str") };
    s.as_str().expect("utf-8")
}

#[test]
fn authored_data_matches_the_oracle() {
    let fixture = include_str!("fixtures/authored.jsonl");
    let options = DumpsOptions {
        ensure_ascii: false,
        sort_keys: false,
        allow_nan: false,
        compact: true,
    };
    let mut checked = 0;
    for line in fixture.lines() {
        let record = loads(&PyStr::from(line), &mut Hooks::default()).expect("fixture line");
        let id = text(get(&record, "id"));
        let (ast, root) = decode_document(text(get(&record, "ast"))).expect("document");
        let nodes = preorder(&ast, root.expect("root"));
        let Value::Array(items) = get(&record, "authored") else {
            panic!("authored")
        };
        for item in items {
            let Value::Array(parts) = item else {
                panic!("item")
            };
            let [Value::Int(position), Value::Bool(flag), expected] = parts.as_slice() else {
                panic!("item shape")
            };
            let position: usize = position.decimal_unlimited().parse().expect("position");
            let actual =
                match _authored_data(&ast, Some(nodes[position]), &"m.pietto".into(), *flag) {
                    Ok(value) => json::dumps(&value, &options)
                        .expect("dumps")
                        .as_str()
                        .expect("utf-8")
                        .to_owned(),
                    Err(error) => format!("{:?}", error.kind),
                };
            assert_eq!(
                actual,
                text(expected),
                "{id} node {position} occurrence={flag}"
            );
            checked += 1;
        }
    }
    assert!(checked > 200, "{checked} cells");
}
