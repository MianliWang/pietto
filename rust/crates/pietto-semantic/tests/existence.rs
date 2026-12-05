//! `semantic.existence_generators` against the oracle:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dumps dir> PIETTO_EXISTENCE_FACTS=<dump_existence.py OUT.txt> \
//!     cargo test -p pietto-semantic --test existence -- --ignored
//! ```

mod common;

use common::{check_corpus, sp, walk};
use pietto_ast::ast_nodes::{Ast, NameOrDotted, NodeId, NodeKind, Script};
use pietto_ast::codec::encode_document;
use pietto_semantic::py::JoinFilterClauseOrWhereClause;
use pietto_semantic::semantic::existence_generators as x;

fn at(ast: &Ast, raw: NodeId) -> String {
    format!("{}@{}", ast.kind(raw).name(), sp(ast, raw))
}

fn document(ast: &Ast, raw: NodeId) -> String {
    encode_document(ast, Some(raw))
        .expect("encode")
        .trim_end_matches('\n')
        .to_owned()
}

fn value_line(ast: &Ast, v: &x::AnyValueInfo) -> String {
    format!(
        "{} {} {} {} {} {} {} {}",
        sp(ast, v.authored_expression.raw()),
        at(ast, v.authored_owner.raw()),
        at(ast, v.authored_context),
        v.authored_join_count,
        sp(ast, v.expression.raw()),
        at(ast, v.owner.raw()),
        at(ast, v.context),
        v.join_prefix_count
    )
}

fn facts(ast: &mut Ast, root: NodeId) -> Vec<String> {
    let tree = walk(ast, root);
    let filters = |raw: NodeId| match ast.kind(raw) {
        NodeKind::TableDef => !ast
            .get(ast.cast::<pietto_ast::ast_nodes::TableDef>(raw).unwrap())
            .join_filters
            .is_empty(),
        NodeKind::QueryDef => !ast
            .get(ast.cast::<pietto_ast::ast_nodes::QueryDef>(raw).unwrap())
            .join_filters
            .is_empty(),
        NodeKind::SelectBody => !ast
            .get(ast.cast::<pietto_ast::ast_nodes::SelectBody>(raw).unwrap())
            .join_filters
            .is_empty(),
        _ => false,
    };
    if !tree
        .iter()
        .any(|&raw| ast.kind(raw) == NodeKind::AnyExpr || filters(raw))
    {
        return vec![];
    }
    let script = ast.cast::<Script>(root).unwrap();
    let mut lines = Vec::new();
    for (index, (expression, owner, scope, prefix)) in
        x::_any_inventory(ast, script).into_iter().enumerate()
    {
        lines.push(format!(
            "I {index:04} {} {} {} {prefix}",
            sp(ast, expression.raw()),
            at(ast, owner.raw()),
            at(ast, scope)
        ));
    }
    let mut trace = x::AnyValueTrace::new(ast, script, &[]);
    let values = x::collect_any_values(ast, script, &trace);
    for (index, v) in values.iter().enumerate() {
        lines.push(format!("V {index:04} {}", value_line(ast, v)));
    }
    let mut record = |ast: &Ast, before: NodeId, after: NodeId| trace.record(ast, before, after);
    let (normalized, uses, diagnostics) =
        x::normalize_existence_generators(ast, script, Some(&mut record), false);
    lines.push(format!(
        "N script {}",
        if normalized == script {
            "same".to_owned()
        } else {
            document(ast, normalized.raw())
        }
    ));
    for (index, u) in uses.iter().enumerate() {
        let clause = ast.get(u.clause);
        let context = match u.context {
            JoinFilterClauseOrWhereClause::JoinFilterClause(id) => id.raw(),
            JoinFilterClauseOrWhereClause::WhereClause(id) => id.raw(),
        };
        lines.push(format!(
            "N use {index:04} {} {} {} {} {} {} {} {} {} {}",
            sp(ast, u.expression.raw()),
            at(ast, u.authored_owner.raw()),
            at(ast, context),
            at(ast, u.owner.raw()),
            u8::from(u.owner == u.authored_owner),
            sp(ast, u.clause.raw()),
            clause.kind.value(),
            clause.target_binding_name,
            u.input_ordinal,
            u.preceding_join_count
        ));
    }
    for (index, d) in diagnostics.iter().enumerate() {
        lines.push(format!("N diag {index:04} {}", d.repr()));
    }
    for (index, v) in x::rebind_any_values(ast, script, normalized, &values, &trace)
        .iter()
        .enumerate()
    {
        lines.push(format!("V after {index:04} {}", value_line(ast, v)));
    }
    let stripped = x::without_any(ast, normalized);
    for (index, u) in x::rebind_existence_generators(ast, normalized, stripped, &uses)
        .iter()
        .enumerate()
    {
        lines.push(format!(
            "B {index:04} {} {} {}",
            at(ast, u.owner.raw()),
            sp(ast, u.clause.raw()),
            u.input_ordinal
        ));
    }
    let binders = x::any_binders(ast, &uses);
    for raw in walk(ast, normalized.raw()) {
        let name = match ast.kind(raw) {
            NodeKind::NameExpr => NameOrDotted::NameExpr(ast.cast(raw).unwrap()),
            NodeKind::DottedNameExpr => NameOrDotted::DottedNameExpr(ast.cast(raw).unwrap()),
            _ => continue,
        };
        lines.push(format!(
            "R {} {}",
            sp(ast, raw),
            x::written_read(ast, name, &binders)
        ));
    }
    let without = x::without_any(ast, script);
    lines.push(format!("W {}", document(ast, without.raw())));
    lines
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_EXISTENCE_FACTS"]
fn corpus_existence_facts() {
    check_corpus("PIETTO_EXISTENCE_FACTS", facts);
}
