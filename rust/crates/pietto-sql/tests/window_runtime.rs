//! `window_runtime_semantically_equal` over every oracle window call of the dump
//! (`tools/irsql/ir_dump.py`): a call equals a copy moved elsewhere in the source (spans) and
//! stripped of its named use, and differs from a copy over another
//! argument list or with None at the other end of its order. The dump is
//! `IRSQL_DUMP`, or else the subset `tests/fixtures/ir.jsonl`.

use std::sync::Arc;

use pietto_ir::ir::model::{DefinitionIR, ExpressionIR, SourceSpan, WindowCallIR};
use pietto_ir::oracle_codec::{dec_ScriptIR, get, lookup, parse};
use pietto_sql::sql::window_strategy::window_runtime_semantically_equal;

fn windows(expression: &ExpressionIR, out: &mut Vec<Arc<WindowCallIR>>) {
    if let ExpressionIR::WindowCallIR(node) = expression {
        out.push(node.clone());
    }
    for nested in expression.nested_expressions() {
        windows(nested, out);
    }
}

#[test]
fn runtime_equality_ignores_provenance_only() {
    let path = std::env::var_os("IRSQL_DUMP").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ir.jsonl"),
        std::path::PathBuf::from,
    );
    let text = std::fs::read_to_string(path).expect("the oracle dump");
    let mut calls = Vec::new();
    for line in text.lines() {
        let record = parse(line);
        let Some(ir) = lookup(&record, "ir").filter(|ir| !matches!(ir, pyvalue::json::Value::Null))
        else {
            continue;
        };
        for definition in &dec_ScriptIR(ir).definitions {
            if let DefinitionIR::RelationIR(relation) = definition {
                for projection in &relation.projections {
                    windows(&projection.expression, &mut calls);
                }
            }
        }
        let _ = get(&record, "id");
    }
    assert!(!calls.is_empty());
    for call in &calls {
        let moved = Arc::new(WindowCallIR {
            span: Arc::new(SourceSpan {
                path: Some("elsewhere".into()),
                line: 99,
                column: 1,
                end_line: 99,
                end_column: 2,
            }),
            named_use: None,
            ..(**call).clone()
        });
        assert!(window_runtime_semantically_equal(call, &moved));
        let mut arguments = call.arguments.clone();
        arguments.push(
            call.arguments
                .first()
                .cloned()
                .unwrap_or_else(|| ExpressionIR::WindowCallIR(call.clone())),
        );
        let other = Arc::new(WindowCallIR {
            arguments,
            ..(**call).clone()
        });
        assert!(!window_runtime_semantically_equal(call, &other));
        let mut spec = (*call.spec).clone();
        let first = Arc::make_mut(&mut spec.order_by[0]);
        first.nulls_first = !first.nulls_first;
        let placed = Arc::new(WindowCallIR {
            spec: Arc::new(spec),
            ..(**call).clone()
        });
        assert!(!window_runtime_semantically_equal(call, &placed));
    }
    eprintln!(
        "window runtime equality: {} oracle window calls",
        calls.len()
    );
}
