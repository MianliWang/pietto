use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, AggregateWindowCallIR, BinaryIR, ExpressionIR, LiteralIR, NullabilityIR,
    StaticValue, TypeRefIR, WindowFrameBoundIR, WindowFrameBoundKindIR, WindowFrameExclusionIR,
    WindowFrameIR, WindowFrameUnitIR, WindowSpecIR,
};

use crate::forge::build;
use crate::forge_l5fp_front1::{last_relation, projections};

fn window(expression: &ExpressionIR) -> Arc<AggregateWindowCallIR> {
    match expression {
        ExpressionIR::AggregateWindowCallIR(call) => call.clone(),
        other => panic!("{other:?} is not an AggregateWindowCallIR"),
    }
}

/// `expression.value_type`.
fn value_type(expression: &ExpressionIR) -> Arc<TypeRefIR> {
    match expression {
        ExpressionIR::FieldRefIR(item) => item.value_type.clone(),
        ExpressionIR::LiteralIR(item) => item.value_type.clone(),
        other => panic!("{other:?}: no value type read here"),
    }
}

fn binary(
    left: ExpressionIR,
    operator: &str,
    right: ExpressionIR,
    like: &AggregateWindowCallIR,
    ty: Arc<TypeRefIR>,
) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: like.span.clone(),
        value_type: ty,
        left,
        operator: operator.to_owned(),
        right,
    }))
}

/// tests/test_ir_window_aggregate.py::test_aggregate_window_carrier_rejects_forged_argument_and_result_contracts
#[test]
fn test_aggregate_window_carrier_rejects_forged_argument_and_result_contracts() {
    let file = build(
        "shape Row:\n    id: Int\n    amount: Decimal\n    occurred_at: Date\n\
         source rows: Row = postgres.table(\"rows\")\ntable totals:\n    from rows\n    select:\n\
         \x20       total = sum(id) window()\n        decimal_total = sum(amount) window()\n\
         \x20       earliest = min(occurred_at) window()\n        counted = count(id) window()\n",
    );
    let calls: Vec<_> = projections(&last_relation(&file.ir))
        .iter()
        .map(window)
        .collect();
    let [total, decimal_total, earliest, counted] = &calls[..] else {
        panic!("four window aggregates");
    };
    let contract = "contract";
    assert_py_err!(
        forged!(**total, arguments = earliest.arguments.clone()),
        ValueError,
        contract
    );
    assert_py_err!(
        forged!(**total, value_type = earliest.value_type.clone()),
        ValueError,
        contract
    );
    let id = total.arguments[0].clone();
    let literal = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: total.span.clone(),
        value_type: value_type(&id),
        value: StaticValue::Int(1),
    }));
    assert_py_err!(
        forged!(**total, arguments = vec![literal.clone()]),
        ValueError,
        contract
    );
    let invalid_operator = binary(
        id.clone(),
        "/",
        literal.clone(),
        total,
        total.value_type.clone(),
    );
    assert_py_err!(
        forged!(**total, arguments = vec![invalid_operator]),
        ValueError,
        contract
    );
    let ExpressionIR::FieldRefIR(id_field) = &id else {
        panic!("a field argument");
    };
    let wrong_field = with!(**id_field, value_type = earliest.value_type.clone());
    let wrong_leaf = binary(
        ExpressionIR::FieldRefIR(Arc::new(wrong_field)),
        "+",
        literal.clone(),
        total,
        total.value_type.clone(),
    );
    assert_py_err!(
        forged!(**total, arguments = vec![wrong_leaf]),
        ValueError,
        contract
    );
    // Beside a Decimal an Int literal is an exact number of known digits, and a Float is not.
    let decimal_with = |literal: ExpressionIR| {
        let argument = binary(
            decimal_total.arguments[0].clone(),
            "+",
            literal,
            decimal_total,
            decimal_total.value_type.clone(),
        );
        forged!(**decimal_total, arguments = vec![argument])
    };
    decimal_with(literal.clone()).expect("a Decimal and an Int literal");
    let float = ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: total.span.clone(),
        value_type: Arc::new(TypeRefIR {
            canonical_name: "Float".to_owned(),
            ..(*value_type(&id)).clone()
        }),
        value: StaticValue::Float(1.5),
    }));
    assert_py_err!(decimal_with(float), ValueError, contract);
    let forged_grouped_value = ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
        or_zero: false,
        span: total.span.clone(),
        value_type: value_type(&id),
        function: "bogus".to_owned(),
        arguments: total.arguments.clone(),
        order_by: Vec::new(),
    }));
    assert_py_err!(
        forged!(**total, arguments = vec![forged_grouped_value]),
        ValueError,
        contract
    );
    // A window's min reads a field or a grouped value, never another value.
    let least = with!(*total.value_type, nullability = NullabilityIR::Nullable);
    let int_min = forged!(
        **earliest,
        arguments = total.arguments.clone(),
        value_type = Arc::new(least)
    )
    .expect("an Int min");
    let id_plus_one = binary(id.clone(), "+", literal.clone(), total, value_type(&id));
    assert_py_err!(
        forged!(int_min, arguments = vec![id_plus_one]),
        ValueError,
        contract
    );
    let ExpressionIR::FieldRefIR(counted_field) = &counted.arguments[0] else {
        panic!("a field argument");
    };
    let any = Arc::new(TypeRefIR {
        canonical_name: "Any".to_owned(),
        ..(*counted_field.value_type).clone()
    });
    let any_field = with!(**counted_field, value_type = any);
    assert_py_err!(
        forged!(
            **counted,
            arguments = vec![ExpressionIR::FieldRefIR(Arc::new(any_field))]
        ),
        ValueError,
        contract
    );
    let nested = binary(
        ExpressionIR::AggregateWindowCallIR(total.clone()),
        "+",
        literal,
        total,
        total.value_type.clone(),
    );
    assert_py_err!(
        forged!(**total, arguments = vec![nested]),
        ValueError,
        "nested window"
    );
    let bound = |kind| Arc::new(WindowFrameBoundIR { kind, offset: None });
    let groups_frame = WindowFrameIR {
        unit: WindowFrameUnitIR::Groups,
        start: bound(WindowFrameBoundKindIR::UnboundedPreceding),
        end: bound(WindowFrameBoundKindIR::CurrentRow),
        exclusion: WindowFrameExclusionIR::NoOthers,
        frame_is_explicit: true,
        end_is_explicit: true,
        exclusion_is_explicit: false,
    };
    groups_frame.__post_init__().expect("a GROUPS frame");
    let spec: WindowSpecIR = forged!(
        *total.spec,
        order_by = Vec::new(),
        frame = Some(Arc::new(groups_frame))
    )
    .expect("a spec");
    assert_py_err!(
        forged!(**total, spec = Arc::new(spec)),
        ValueError,
        "GROUPS aggregate windows require an ORDER BY"
    );
}
