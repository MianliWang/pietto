//! tests/test_ir_aggregates.py (base `c32efdd`).

use std::sync::Arc;

use pietto_ir::ir::model::{ExpressionIR, NullabilityIR, TypeRefIR, aggregate_call_contract};

use crate::forge_l5fp_qbir2::common::{analyzed, relation};

const EXPRESSION_ARGUMENT_SOURCE_PREFIX: &str = "shape Order:\n    status: Text\n    region: Text\n\
\x20   amount: Int\n    tax: Int\n    score: Float\n    weight: Float\n    price: Decimal\n\
\x20   active: Bool\nsource orders: Order = postgres.table(\"orders\")\n";

fn aggregate(expression: &ExpressionIR) -> &Arc<pietto_ir::ir::model::AggregateCallIR> {
    let ExpressionIR::AggregateCallIR(call) = expression else {
        panic!("an aggregate call");
    };
    call
}

/// tests/test_ir_aggregates.py::test_stddev_aggregate_call_contract_is_one_int_or_float_field
#[test]
fn test_stddev_aggregate_call_contract_is_one_int_or_float_field() {
    for function in ["stddev", "variance", "pvariance", "pstdev"] {
        let built = analyzed(
            &format!(
                "{EXPRESSION_ARGUMENT_SOURCE_PREFIX}table spreads:\n    from orders\n    select:\n\
                 \x20       amount_spread = {function}(amount)\n        price_low = min(price)\n\
                 \x20       total = sum(amount)\n"
            ),
            None,
        );
        let spreads = relation(&built.ir(), "spreads");
        let projection = |name: &str| {
            (spreads.projections.iter())
                .find(|p| p.name.as_deref() == Some(name))
                .expect("a projection")
                .expression
                .clone()
        };
        let (call, price_low, total) = (
            projection("amount_spread"),
            projection("price_low"),
            projection("total"),
        );
        let (call, total) = (aggregate(&call), aggregate(&total));
        let price = aggregate(&price_low).arguments[0].clone();
        let float_result = &call.value_type;
        assert_eq!(call.function, function);
        assert!(aggregate_call_contract(
            function,
            &call.arguments,
            float_result,
            &[],
            false
        ));
        let doubled: Vec<_> = call
            .arguments
            .iter()
            .chain(&call.arguments)
            .cloned()
            .collect();
        let non_null = Arc::new(TypeRefIR {
            nullability: NullabilityIR::NonNull,
            ..(**float_result).clone()
        });
        let total_argument = ExpressionIR::AggregateCallIR(total.clone());
        for (case, arguments, value_type) in [
            ("none", vec![], float_result),
            ("two", doubled, float_result),
            ("decimal", vec![price.clone()], float_result),
            ("aggregate", vec![total_argument], float_result),
            ("non-null", call.arguments.clone(), &non_null),
            ("int result", call.arguments.clone(), &total.value_type),
        ] {
            assert!(
                !aggregate_call_contract(function, &arguments, value_type, &[], false),
                "{function} {case}"
            );
        }
    }
}
