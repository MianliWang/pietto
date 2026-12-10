//! Shared by the corpus fact tests: the `@ <dump>` fact files the
//! `tools/semantic/dump_*.py` oracle tools write, and span text.
#![allow(dead_code)]

use std::collections::BTreeMap;

use pietto_ast::ast_nodes::{Ast, FieldValue, NodeId, Span};
use pietto_ast::codec::decode_document;

#[path = "../../../pietto-ast/tests/vectors/mod.rs"]
pub mod vectors;

pub fn span(span: &Span) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        span.line, span.column, span.end_line, span.end_column, span.occurrence
    )
}

pub fn sp(ast: &Ast, raw: NodeId) -> String {
    span(ast.node(raw).span().expect("a Node"))
}

/// Every node under `root`, as the oracle tools' `nodes()` lists them (order irrelevant: facts are sorted).
pub fn walk(ast: &Ast, root: NodeId) -> Vec<NodeId> {
    fn visit(ast: &Ast, value: &FieldValue, found: &mut Vec<NodeId>) {
        match value {
            FieldValue::Leaf => {}
            FieldValue::Node(raw) => {
                found.push(*raw);
                for (_, field) in ast.fields(*raw) {
                    visit(ast, &field, found);
                }
            }
            FieldValue::Tuple(items) => items.iter().for_each(|item| visit(ast, item, found)),
        }
    }
    let mut found = Vec::new();
    visit(ast, &FieldValue::Node(root), &mut found);
    found
}

/// Compare `facts(ast, root)` with the oracle's lines for every source the fact file lists
/// (`facts_var`, else the in-tree recording `vector`).
pub fn check_corpus(
    facts_var: &str,
    vector: &str,
    facts: impl Fn(&mut Ast, NodeId) -> Vec<String>,
) {
    let oracle = vectors::oracle_text(facts_var, vector);
    let mut expected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut current = "";
    for line in oracle.lines() {
        if let Some(dump) = line.strip_prefix("@ ") {
            current = dump;
            expected.entry(dump).or_default();
        } else {
            expected
                .get_mut(current)
                .expect("a source line first")
                .push(line);
        }
    }
    let (mut lines, mut failures) = (0, Vec::new());
    for (dump, want) in &expected {
        let (mut ast, root) = decode_document(&vectors::ast_dump(dump)).expect("decode");
        let mut got = facts(&mut ast, root.expect("an AST"));
        got.sort();
        lines += want.len();
        if got != *want {
            let first = got.iter().zip(want.iter()).find(|(g, w)| g != w);
            failures.push(format!(
                "{dump}: {} vs {} lines; first difference {first:?}",
                got.len(),
                want.len()
            ));
        }
    }
    println!(
        "{} of {} sources agree ({lines} fact lines)",
        expected.len() - failures.len(),
        expected.len()
    );
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(8)].join("\n")
    );
}
