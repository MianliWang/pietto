//! tests/test_sql_satisfying_sql.py (base `c32efdd`). Python hand-builds the grouped
//! `high_value_regions` relation; the port lowers the file's own `_valid_satisfying_source`
//! (the same GROUP BY region, `sum(amount)` and result predicate) and forges it the same way.

use std::sync::Arc;

use pietto_ir::ir::model::{ExpressionIR, OrderDirectionIR, OrderItemIR, RelationIR};

use crate::forge_l5fp_qbir2::{
    Emitter, compile, fails_closed, mysql, postgres, relation, replace_relation,
};

/// `_valid_satisfying_source(connector=connector)`.
fn valid_satisfying_source(connector: &str) -> String {
    format!(
        "shape Order:\n    region: Text\n    amount: Int\nsource orders: Order = {connector}(\"orders\")\n\
         table revenue:\n    from orders\n    group by:\n        region\n    select:\n        region\n\
         \x20       total_amount = sum(amount)\n    having:\n        total_amount > 1000\n"
    )
}

const CASES: [(&str, Emitter); 2] = [("postgres.table", postgres), ("mysql.table", mysql)];

/// The lowered `revenue` relation, which carries group keys and a result predicate.
fn grouped(connector: &str) -> (pietto_ir::ir::model::ScriptIR, Arc<RelationIR>) {
    let script = compile(
        &valid_satisfying_source(connector),
        "phase25-satisfying-sql.pietto",
    );
    let revenue = relation(&script, "revenue");
    assert!(revenue.result_predicate.is_some() && !revenue.group_keys.is_empty());
    (script, revenue)
}

/// tests/test_sql_satisfying_sql.py::test_result_predicate_without_group_keys_fails_closed_without_artifact
#[test]
fn test_result_predicate_without_group_keys_fails_closed_without_artifact() {
    for (connector, emitter) in CASES {
        let (script, revenue) = grouped(connector);
        let bad = RelationIR {
            group_keys: Vec::new(),
            grouping_sets: Vec::new(),
            ..(*revenue).clone()
        };
        let message = fails_closed(&emitter(&replace_relation(&script, bad)), connector);
        assert!(
            message.contains("result predicate requires GROUP BY"),
            "{connector}: {message}"
        );
    }
}

/// tests/test_sql_satisfying_sql.py::test_malformed_grouped_order_by_remains_fail_closed_with_result_predicate
#[test]
fn test_malformed_grouped_order_by_remains_fail_closed_with_result_predicate() {
    for (connector, emitter) in CASES {
        let (script, revenue) = grouped(connector);
        // `_amount()`: the unselected `amount` field, read here from `sum(amount)`'s argument.
        let ExpressionIR::AggregateCallIR(total) = &revenue.projections[1].expression else {
            panic!("sum(amount)");
        };
        let bad = RelationIR {
            order_by: vec![Arc::new(OrderItemIR {
                expression: total.arguments[0].clone(),
                direction: OrderDirectionIR::Asc,
                nulls_first: false,
                span: revenue.span.clone(),
            })],
            ..(*revenue).clone()
        };
        let message = fails_closed(&emitter(&replace_relation(&script, bad)), connector);
        assert!(
            message.contains("must match a selected"),
            "{connector}: {message}"
        );
    }
}
