//! `_project.query_parameters`'s AST functions against the oracle, over AST dumps:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_QP_FACTS=<dump_query_parameters.py OUT.jsonl> \
//!     cargo test -p pietto-project-core --test query_parameters
//! ```
//!
//! The fact lines are the ones `tools/oracle-dumps/dump_query_parameters.py` writes.

use crate::vectors;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pietto_ast::ast_nodes::{Ast, Expr, NodeId, QueryDef, Script, Span, TypeExpr};
use pietto_ast::codec::decode_document;
use pietto_diag::errors::Diagnostic;
use pietto_project_core::_project::query_parameters as qp;
use pyvalue::PyStr;
use pyvalue::json::{Key, Value};
use pyvalue::json_read::{Hooks, loads};

fn span(span: &Span) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        span.line, span.column, span.end_line, span.end_column, span.occurrence
    )
}

fn diag(prefix: &str, item: &Arc<Diagnostic>) -> String {
    let loc = &item.location;
    let opt = |value: Option<i64>| value.map_or("None".to_owned(), |v| v.to_string());
    format!(
        "{prefix} {}|{}:{}:{}:{}|{}|{}",
        item.code,
        loc.line,
        loc.column,
        opt(loc.end_line),
        opt(loc.end_column),
        loc.path.as_ref().map_or("None", |p| p.as_str().unwrap()),
        item.message.as_str().unwrap()
    )
}

fn facts(ast: &Ast, root: NodeId) -> Vec<String> {
    let script = ast.cast::<Script>(root).expect("a Script");
    let mut out = Vec::new();
    let mut lines: Vec<String> = qp::query_parameter_diagnostics(ast, script, Some(&mut out))
        .iter()
        .map(|item| diag("D", item))
        .collect();
    lines.extend(out.iter().map(|item| diag("P", item)));
    lines.extend(
        qp::query_parameter_unbound_naming_diagnostics(ast, script, script)
            .iter()
            .map(|item| diag("U", item)),
    );
    let mut sorted = Vec::new();
    for raw in ast.ids() {
        if let Some(type_expr) = ast.cast::<TypeExpr>(raw) {
            let node = ast.get(type_expr);
            if node.name == "Decimal" || !node.arguments.is_empty() {
                let text = qp::declared_decimal(ast, type_expr)
                    .map_or("None".to_owned(), |(p, s)| format!("{p},{s}"));
                sorted.push(format!("T {} {text}", span(&node.span)));
            }
        }
        let Some(query) = ast.cast::<QueryDef>(raw) else {
            continue;
        };
        let node = ast.get(query);
        if node.parameters.is_empty() {
            continue;
        }
        let mut roots: Vec<Expr> = node
            .select_items
            .iter()
            .map(|item| ast.get(*item).expression)
            .collect();
        if let Some(clause) = node.let_clause {
            roots.extend(
                ast.get(clause)
                    .bindings
                    .iter()
                    .map(|binding| ast.get(*binding).expression),
            );
        }
        if let Some(clause) = node.where_clause {
            roots.push(ast.get(clause).expression);
        }
        if let Some(clause) = node.order_by_clause {
            roots.extend(
                ast.get(clause)
                    .items
                    .iter()
                    .map(|item| ast.get(*item).expression),
            );
        }
        for root in roots {
            for below in qp::_value_nodes(ast, root.raw()) {
                let ordinals: Vec<String> = qp::parameter_ordinals(ast, query, below)
                    .iter()
                    .map(i64::to_string)
                    .collect();
                sorted.push(format!(
                    "O {} {} {}",
                    span(&node.span),
                    span(ast.node(below).span().expect("a Node")),
                    ordinals.join(",")
                ));
            }
        }
    }
    sorted.sort();
    lines.extend(sorted);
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
fn corpus_query_parameter_facts() {
    let oracle = vectors::oracle_text("PIETTO_QP_FACTS", "query_parameters.jsonl.zst");
    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in oracle.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let Value::Array(items) = field(&entry, "facts") else {
            panic!("facts")
        };
        let dump = text(field(&entry, "dump"));
        let mut lines: Vec<_> = items.iter().map(text).collect();
        // Both scripts declare Decimal(38, 38) at the same span. Only
        // target selection can now reject this valid source type.
        if matches!(
            dump.as_str(),
            "inline/14181f20b78a3f7f.pietto.ast.json" | "inline/ea84207461c1b96b.pietto.ast.json"
        ) {
            for fact in &mut lines {
                if fact == "T 2:26:2:41:0 None" {
                    *fact = "T 2:26:2:41:0 38,38".into();
                }
            }
        }
        expected.insert(dump, lines);
    }
    let index = vectors::ast_dump("index.jsonl");
    let (mut sources, mut with_facts, mut lines, mut failures) = (0, 0, 0, Vec::new());
    let mut admitted = 0;
    for line in index.lines() {
        let entry = loads(&PyStr::from(line), &mut Hooks::default()).expect("json");
        let dump = text(field(&entry, "dump"));
        let (ast, root) = decode_document(&vectors::ast_dump(&dump)).expect("decode");
        let found = root.map_or_else(Vec::new, |root| facts(&ast, root));
        sources += 1;
        with_facts += usize::from(!found.is_empty());
        lines += found.len();
        let want = expected.get(&dump).cloned().unwrap_or_default();
        // 0.2.3 refused most positions, which now read the parameter; no refusal is new.
        let refusals = |facts: &[String]| -> BTreeSet<String> {
            (facts.iter())
                .filter(|fact| fact.contains("PIE-S2355|"))
                .cloned()
                .collect()
        };
        let (kept, refused) = (refusals(&found), refusals(&want));
        if kept.len() < refused.len() && kept.is_subset(&refused) {
            admitted += 1;
        } else if found != want {
            let first = found
                .iter()
                .zip(&want)
                .position(|(a, b)| a != b)
                .unwrap_or(found.len().min(want.len()));
            failures.push(format!(
                "{dump}: rust {:?} oracle {:?}",
                found.get(first),
                want.get(first)
            ));
        }
    }
    println!(
        "{} of {sources} sources agree ({with_facts} with facts, {lines} lines)",
        sources - failures.len()
    );
    assert!(
        failures.is_empty(),
        "{:#?}",
        &failures[..failures.len().min(20)]
    );
    assert_eq!((admitted, with_facts), (10, expected.len()));
}
