//! `row_expression_schema`'s expression readers against the oracle:
//!
//! ```text
//! PIETTO_AST_DUMPS=<dump_ast.py OUT_DIR> PIETTO_REXPR_HANDMADE=<HANDMADE_OUT> \
//! PIETTO_REXPR_FACTS=<dump_rexpr.py OUT.jsonl> \
//!     cargo test -p pietto-project-core --test rexpr
//! ```

use crate::common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::span;
use pietto_ast::ast_nodes::{Ast, Expr};
use pietto_project_core::_project::row_expression_schema as rs;

/// The value, or `E ValueError: <message>` for a panic (Python's `ValueError`).
fn attempt(call: impl FnOnce() -> String) -> String {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|payload| {
        let message = payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        // A panic may already carry its kind (`"ValueError: ..."`, the crate's convention).
        let message = message.strip_prefix("ValueError: ").unwrap_or(&message);
        format!("E ValueError: {message}")
    })
}

fn facts(ast: &Ast) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in ast.ids() {
        let Some(expression) = Expr::of(ast, raw) else {
            continue;
        };
        let head = format!(
            "X {} {:?}",
            span(ast.node(raw).span().expect("a Node")),
            expression.kind()
        );
        let generator = matches!(expression, Expr::GeneratorExpr(_));
        let children = attempt(|| {
            rs::_child_expressions(ast, expression)
                .into_iter()
                .map(|child| span(ast.node(child.raw()).span().expect("a Node")))
                .collect::<Vec<_>>()
                .join(" ")
        });
        lines.push(format!(
            "{}{head} C {children}",
            if generator { "Z " } else { "" }
        ));
        let location = rs::_expression_location(ast, expression, Some(&"fb".into()));
        let name = rs::_direct_lookup_name(ast, expression, Some("r"));
        lines.push(format!(
            "{head} N {} L {}",
            name.as_deref().unwrap_or("None"),
            location.repr()
        ));
        let value = attempt(|| {
            let value = rs::_contains_semantic_aggregate(ast, expression);
            common::py_bool(value).to_owned()
        });
        lines.push(format!("Z {head} A {value}"));
    }
    lines.sort();
    lines
}

#[test]
fn corpus_expression_readers() {
    let expected = common::expected("PIETTO_REXPR_FACTS", "rexpr.jsonl.zst");
    let quiet = crate::thread_hook::thread_panic_hook(|_| {});
    let (mut total, mut lines, mut failures) = (0, 0, Vec::new());
    for (name, ast, _) in common::sources(
        "PIETTO_REXPR_HANDMADE",
        "rexpr-handmade.pack.zst",
        &["\"BlockRelationDef\""],
    ) {
        let found = facts(&ast);
        let want = expected.get(&name).cloned().unwrap_or_default();
        total += 1;
        lines += found.len();
        if found != want {
            failures.push(format!(
                "{name}:\n{}",
                common::first_difference(&found, &want)
            ));
        }
    }
    drop(quiet);
    println!(
        "{} of {total} sources agree ({lines} lines)",
        total - failures.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}
