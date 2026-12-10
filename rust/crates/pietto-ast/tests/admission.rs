//! `_syntax_admission`'s AST readers against the oracle, over the corpus:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_ADMISSION_FACTS=<dump_admission.py OUT.jsonl> \
//!     cargo test -p pietto-ast --test integration admission::
//! ```
//!
//! The fact lines are the ones `tools/oracle-dumps/dump_admission.py` writes.

use crate::vectors;

use std::collections::{BTreeMap, BTreeSet};

use pietto_ast::ast_nodes::{Ast, Span};
use pietto_ast::codec::decode_document;
use pietto_ast::syntax_admission::{
    Body, UnnestInput, admitted_header, unnest_lets, unnest_source_inputs,
};
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn span(span: &Span) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        span.line, span.column, span.end_line, span.end_column, span.occurrence
    )
}

fn node_span(ast: &Ast, raw: pietto_ast::ast_nodes::NodeId) -> String {
    span(ast.node(raw).span().expect("a Node"))
}

fn facts(ast: &Ast) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in ast.ids() {
        if admitted_header(ast, raw) {
            lines.push(format!("H {}", node_span(ast, raw)));
        }
        let Some(body) = Body::of(ast, raw) else {
            continue;
        };
        let head = format!("B {}", node_span(ast, raw));
        for (let_id, joins) in unnest_lets(ast, body, &BTreeSet::new()) {
            let head = format!("{head} L {}", span(&ast.get(let_id).span));
            let joins: Vec<String> = joins
                .iter()
                .map(|join| span(&ast.get(*join).span))
                .collect();
            lines.push(format!("{head} J {}", joins.join(" ")));
            for (index, (name, input)) in unnest_source_inputs(ast, body, let_id)
                .into_iter()
                .enumerate()
            {
                let (class, raw) = match input {
                    UnnestInput::FromClause(id) => ("FromClause", id.raw()),
                    UnnestInput::TableFunctionFromClause(id) => {
                        ("TableFunctionFromClause", id.raw())
                    }
                    UnnestInput::JoinClause(id) => ("JoinClause", id.raw()),
                };
                lines.push(format!(
                    "{head} I #{index} {name} {class} {}",
                    node_span(ast, raw)
                ));
            }
        }
    }
    lines.sort();
    lines
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().expect("utf-8").to_owned(),
        _ => panic!("expected a string"),
    }
}

fn field<'v>(value: &'v Value, name: &str) -> &'v Value {
    let Value::Object(pairs) = value else {
        panic!("expected an object")
    };
    &pairs
        .iter()
        .find(|(key, _)| matches!(key, Key::Str(key) if key.as_str() == Some(name)))
        .expect(name)
        .1
}

#[test]
fn corpus_admission_facts() {
    let oracle = vectors::oracle_text("PIETTO_ADMISSION_FACTS", "admission.jsonl.zst");
    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let Value::Array(items) = field(&entry, "facts") else {
            panic!("facts")
        };
        expected.insert(
            text(field(&entry, "dump")),
            items.iter().map(text).collect(),
        );
    }
    let index = vectors::ast_dump("index.jsonl");
    let (mut sources, mut with_facts, mut failures) = (0, 0, Vec::new());
    for line in index.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let dump = text(field(&entry, "dump"));
        let (ast, _) = decode_document(&vectors::ast_dump(&dump)).expect("decode");
        let found = facts(&ast);
        sources += 1;
        with_facts += usize::from(!found.is_empty());
        if found != expected.get(&dump).cloned().unwrap_or_default() {
            failures.push(dump);
        }
    }
    println!(
        "{} of {sources} sources agree ({with_facts} with facts)",
        sources - failures.len()
    );
    assert_eq!(with_facts, expected.len());
    assert!(
        failures.is_empty(),
        "{:#?}",
        &failures[..failures.len().min(20)]
    );
}
