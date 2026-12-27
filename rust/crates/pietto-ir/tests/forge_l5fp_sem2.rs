//! Lane l5fp-sem2's ports whose subject is the IR model.

use pietto_ir::ir::model::{NamedWindowDeclarationIR, NamedWindowUseIR, RelationIR, WindowCallIR};

/// tests/test_semantic_window_named.py::test_named_window_ir_stays_private_and_target_neutral
///
/// "No `strategy` field" is the exhaustive patterns below: a new field fails
/// to compile. The `pietto.ir` re-export and `__all__` pins are Python module
/// surface with no Rust image (`NamedWindowDeclarationIR` and
/// `NamedWindowUseIR` live only in `pietto_ir::ir::model`).
#[test]
fn test_named_window_ir_stays_private_and_target_neutral() {
    fn relation_fields(relation: &RelationIR) {
        let RelationIR {
            symbol: _,
            name: _,
            kind: _,
            source: _,
            filter: _,
            distinct: _,
            projections: _,
            row_schema: _,
            span: _,
            order_by: _,
            limit: _,
            group_keys: _,
            grouping_sets: _,
            result_predicate: _,
            qualify: _,
            named_windows: _,
            inputs: _,
            joins: _,
            set: _,
        } = relation;
    }
    fn window_call_fields(call: &WindowCallIR) {
        let WindowCallIR {
            span: _,
            value_type: _,
            identity: _,
            arguments: _,
            spec: _,
            null_treatment: _,
            null_treatment_is_explicit: _,
            nth_direction: _,
            nth_direction_is_explicit: _,
            named_use: _,
        } = call;
    }
    let _ = (relation_fields, window_call_fields);
    let _: [Option<(NamedWindowDeclarationIR, NamedWindowUseIR)>; 1] = [None];
}

/// tests/test_semantic_window_ordering.py::test_multi_key_ordered_window_ir_lowering_fails_closed_with_pie_i1000
///
/// `_exercise_contract_case(69, case)`: the two-key ordered window of each
/// identity lowers to a `WindowCallIR` with source-ordered directions.
#[test]
fn test_multi_key_ordered_window_ir_lowering_fails_closed_with_pie_i1000() {
    use pietto_ast::ast_nodes::{Definition, Expr};
    use pietto_diag::errors::StrOrPath;
    use pietto_ir::ir::lowering::lower_expr;
    use pietto_ir::ir::model::{ExpressionIR, OrderDirectionIR};
    use pyvalue::PyStr;

    for name in [
        "row_number",
        "rank",
        "dense_rank",
        "percent_rank",
        "cume_dist",
        "ntile",
    ] {
        let call = if name == "ntile" {
            "ntile(4)".to_owned()
        } else {
            format!("{name}()")
        };
        let source = format!(
            "shape Row:\n    id: Int\n    observed_at: Timestamp\n    label: Text | None\n    \
             nullable_id: Int | None\nsource rows: Row = postgres.table(\"rows\")\n\
             query ranked:\n    from rows\n    select:\n        ranking_value = {call} window(\n\
             \x20           order by\n                id,\n                observed_at desc)\n"
        );
        let path = PyStr::from("slice11.pietto");
        let parsed = pietto_syntax::parser_api::parse_source(&source, Some(StrOrPath::Str(&path)));
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let (mut ast, script) = (parsed.nodes, parsed.ast.expect("a script"));
        let Some(Definition::QueryDef(relation)) = ast.get(script).definitions.last().copied()
        else {
            panic!("a query");
        };
        let semantic = pietto_semantic::semantic::analyzer::analyze(&mut ast, script, None);
        let item = *ast.get(relation).select_items.last().expect("an item");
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
        assert!(lowered.diagnostics.is_empty());
        let Some(ExpressionIR::WindowCallIR(window)) = &lowered.expression else {
            panic!("{:?}", lowered.expression);
        };
        assert_eq!(window.identity.name, name);
        assert_eq!(
            (window.spec.order_by.iter())
                .map(|item| (item.direction, item.direction_is_explicit))
                .collect::<Vec<_>>(),
            [
                (OrderDirectionIR::Asc, false),
                (OrderDirectionIR::Desc, true)
            ]
        );
    }
}
