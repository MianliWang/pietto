//! Ports of lane l5fp-sem1 (L5 forge index) whose subject lives in
//! pietto-ir: `tests/test_semantic_window_partition_binding.py` (base
//! `c32efdd`), its IR-lowering `port-crate` row (l5tsem4).

use pietto_ast::ast_nodes::{Definition, Expr};
use pietto_diag::errors::StrOrPath;
use pietto_ir::ir::lowering::lower_expr;
use pietto_ir::ir::model::ExpressionIR;
use pietto_semantic::semantic::analyzer::analyze;
use pyvalue::PyStr;

const IDENTITIES: [&str; 6] = [
    "row_number",
    "rank",
    "dense_rank",
    "percent_rank",
    "cume_dist",
    "ntile",
];

/// tests/test_semantic_window_partition_binding.py::test_partitioned_window_ir_lowering_preserves_partition_operands
#[test]
fn test_partitioned_window_ir_lowering_preserves_partition_operands() {
    for identity in IDENTITIES {
        let call = if identity == "ntile" {
            "ntile(4)".to_owned()
        } else {
            format!("{identity}()")
        };
        let source = format!(
            "shape Row:\n    id: Int\n    observed_at: Timestamp\n    label: Text | None\n\
             \x20   nullable_id: Int | None\nsource rows: Row = postgres.table(\"rows\")\n\
             query ranked:\n    from rows\n    select:\n        ranking_value = {call} window(\n\
             \x20           partition by\n                id,\n                label\n\
             \x20           order by\n                observed_at)\n"
        );
        let path = PyStr::from("slice10.pietto");
        let parsed = pietto_syntax::parser_api::parse_source(&source, Some(StrOrPath::Str(&path)));
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let (mut ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
        let semantic = analyze(&mut ast, script, None);
        let Some(Definition::QueryDef(query)) = ast.get(script).definitions.last().copied() else {
            panic!("not a query");
        };
        let item = *ast.get(query).select_items.last().expect("an item");
        let expression = ast.get(item).expression;
        assert!(matches!(expression, Expr::WindowExpr(_)));
        let lowered = lower_expr(
            &ast,
            expression,
            &semantic.model,
            None,
            None,
            None,
            None,
            None,
            None,
        )
        .expect("lowered");
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let Some(ExpressionIR::WindowCallIR(window)) = &lowered.expression else {
            panic!("not a WindowCallIR: {:?}", lowered.expression);
        };
        assert_eq!(window.identity.name, identity);
        assert_eq!(window.spec.partition_by.len(), 2);
        assert_eq!(window.spec.order_by.len(), 1);
    }
}
