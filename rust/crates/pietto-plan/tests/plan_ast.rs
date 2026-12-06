//! The plan's pure AST readers against the oracle, over the corpus ASTs:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dumps dir> PIETTO_PLAN_AST_FACTS=<tools/plan/dump_plan_ast.py OUT.txt> \
//!     cargo test -p pietto-plan --test plan_ast -- --ignored
//! ```

#[path = "../../pietto-semantic/tests/common/mod.rs"]
mod common;

use std::collections::HashSet;

use pietto_ast::ast_nodes::{Ast, Expr, NodeId};
use pietto_plan::_project::project_sql_plan as plan;
use pietto_plan::_project::project_sql_plan::Raised;
use pietto_plan::_project::project_sql_plan_aggregation as aggregation;
use pietto_plan::_project::project_sql_plan_expressions as row;
use pietto_plan::_project::project_sql_plan_literals as literals;

fn n(ast: &Ast, raw: NodeId) -> String {
    format!("{}@{}", ast.node(raw).kind().name(), common::sp(ast, raw))
}

fn opt(ast: &Ast, node: Option<Expr>) -> String {
    node.map_or_else(|| "-".to_owned(), |node| n(ast, node.raw()))
}

fn guarded(read: impl FnOnce() -> Result<String, Raised>) -> String {
    read().unwrap_or_else(|raised| format!("!{}: {}", raised.class, raised.message))
}

fn join(ast: &Ast, nodes: &[Expr]) -> String {
    nodes
        .iter()
        .map(|node| n(ast, node.raw()))
        .collect::<Vec<_>>()
        .join(" ")
}

fn facts(ast: &Ast, root: NodeId) -> Vec<String> {
    let no = |_: Expr| false;
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    for raw in common::walk(ast, root) {
        if let Some(source) = ast.cast::<pietto_ast::ast_nodes::SourceDef>(raw)
            && seen.insert(raw)
        {
            let call = plan::_static_connector(ast, source);
            lines.push(format!(
                "D {} {}",
                n(ast, raw),
                opt(ast, call.map(Expr::CallExpr))
            ));
        }
        let Some(e) = Expr::of(ast, raw) else {
            continue;
        };
        if !seen.insert(raw) {
            continue;
        }
        let k = n(ast, raw);
        lines.push(format!(
            "S {k} {}",
            guarded(|| Ok(join(ast, &row::scalar_nodes(ast, e, &[], &no)?)))
        ));
        if let Some((op, read, body, test)) = row::list_parts(ast, e, &no) {
            lines.push(format!(
                "P {k} {op} {} {} {}",
                n(ast, read.raw()),
                opt(ast, body),
                opt(ast, test)
            ));
        }
        lines.push(format!(
            "R {k} {}",
            guarded(|| Ok(row::element_reads(ast, e, &no)?
                .iter()
                .map(|(leaf, (op, field))| format!(
                    "{}={}.{field}",
                    n(ast, *leaf),
                    n(ast, op.raw())
                ))
                .collect::<Vec<_>>()
                .join(" ")))
        ));
        lines.push(format!(
            "L {k} {}",
            guarded(|| Ok(literals::literal_nodes(ast, e, &[])?
                .iter()
                .map(|(literal, ancestry)| {
                    let parents: Vec<String> = ancestry
                        .iter()
                        .map(|(p, i)| format!("{}#{i}", n(ast, p.raw())))
                        .collect();
                    format!("{}[{}]", n(ast, literal.raw()), parents.join(","))
                })
                .collect::<Vec<_>>()
                .join(" ")))
        ));
        lines.push(format!(
            "A {k} {}",
            join(ast, &aggregation::_argument_nodes(ast, e))
        ));
        if let Expr::CallExpr(call) = e {
            let filtered =
                aggregation::filtered_function(ast, e).unwrap_or_else(|| "None".to_owned());
            lines.push(format!(
                "C {k} {} | {filtered}",
                join(ast, &aggregation::call_arguments(ast, call))
            ));
            let symbol = plan::_callable_symbol(ast, call);
            lines.push(format!(
                "K {k} {}",
                symbol.map_or_else(|| "-".to_owned(), |s| s.name.clone())
            ));
        }
        lines.push(format!(
            "O {k} {}",
            guarded(|| Ok(join(ast, &plan::outer_scalar_nodes(ast, e, &no)?)))
        ));
    }
    lines
}

#[test]
#[ignore = "needs PIETTO_AST_DUMPS and PIETTO_PLAN_AST_FACTS"]
fn plan_ast_readers_match_the_oracle() {
    common::check_corpus("PIETTO_PLAN_AST_FACTS", |ast, root| facts(ast, root));
}
