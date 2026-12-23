//! `tests/test_sql_numeric_literal_aggregate_sql.py` (base `c32efdd`): its hand-built aggregate IR.

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, BinaryIR, CallIR, ExpressionIR, FieldId, FieldRefIR, LiteralIR, NullabilityIR,
    SourceSpan, StaticValue, SymbolId, SymbolNamespace, TypeKindIR, TypeRefIR,
};

use super::{EMITTERS, assert_fails_closed, compile, emit_with_projection, single_relation};

const BASE_SHAPE: &str = "shape Order:\n    region: Text\n    status: Text\n    amount: Int\n    tax: Int\n    \
                          score: Float\n    weight: Float\n    price: Decimal\n    discount: Decimal\n    active: Bool\n";

/// `_source(connector, select_body)` with the defaults.
fn source(connector: &str, select_body: &str) -> String {
    format!(
        "{BASE_SHAPE}source orders: Order = {connector}(\"orders\")\ntable aggregate_stats:\n    from orders\n    \
         select:\n        {select_body}\n"
    )
}

fn span() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some("phase28-numeric-literal-aggregate-sql.pietto".into()),
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
    })
}

fn symbol(namespace: SymbolNamespace, name: &str) -> Arc<SymbolId> {
    Arc::new(SymbolId {
        namespace,
        name: name.into(),
    })
}

/// `INT_NON_NULL` and the other module constants (`replace(..., nullability=...)`).
fn builtin(name: &str, nullability: NullabilityIR) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: Some(symbol(SymbolNamespace::Type, name)),
        canonical_symbol: Some(symbol(SymbolNamespace::Type, name)),
        declared_name: name.into(),
        canonical_name: name.into(),
        kind: TypeKindIR::Builtin,
        canonical_kind: TypeKindIR::Builtin,
        nullability,
        digits: Default::default(),
    })
}

fn field(name: &str, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span(),
        value_type,
        name: name.into(),
        qualifier: vec![],
        field: Some(Arc::new(FieldId {
            owner: Some(symbol(SymbolNamespace::Relation, "orders")),
            name: name.into(),
            input: None,
        })),
    }))
}

fn literal(value: StaticValue, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::LiteralIR(Arc::new(LiteralIR {
        span: span(),
        value_type,
        value,
    }))
}

fn call(callee: &str, value_type: Arc<TypeRefIR>, argument: ExpressionIR) -> ExpressionIR {
    ExpressionIR::CallIR(Arc::new(CallIR {
        span: span(),
        value_type,
        callee: callee.into(),
        callee_symbol: Some(symbol(SymbolNamespace::Callable, callee)),
        arguments: vec![argument],
    }))
}

fn binary(
    left: ExpressionIR,
    operator: &str,
    right: ExpressionIR,
    value_type: Arc<TypeRefIR>,
) -> ExpressionIR {
    ExpressionIR::BinaryIR(Arc::new(BinaryIR {
        span: span(),
        value_type,
        left,
        operator: operator.into(),
        right,
    }))
}

fn aggregate(function: &str, value_type: Arc<TypeRefIR>, argument: ExpressionIR) -> ExpressionIR {
    ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
        span: span(),
        value_type,
        function: function.into(),
        arguments: vec![argument],
        order_by: vec![],
    }))
}

/// `_malformed_aggregate(case)`.
fn malformed_aggregate(case: &str) -> ExpressionIR {
    use NullabilityIR::{NonNull, Nullable, Unknown};
    let int = || builtin("Int", NonNull);
    let float = || builtin("Float", NonNull);
    let decimal = || builtin("Decimal", NonNull);
    let text = || builtin("Text", NonNull);
    let text_unknown = || builtin("Text", Unknown);
    let amount = || field("amount", int());
    let tax = || field("tax", int());
    let price = || field("price", decimal());
    let status = || field("status", text());
    match case {
        "sum_literal_argument" => aggregate(
            "sum",
            builtin("Int", Nullable),
            literal(StaticValue::Int(1), int()),
        ),
        "avg_literal_binary_argument" => aggregate(
            "avg",
            builtin("Float", Nullable),
            binary(
                literal(StaticValue::Float(1.5), float()),
                "+",
                literal(StaticValue::Int(2), int()),
                float(),
            ),
        ),
        "sum_bool_literal_argument" => aggregate(
            "sum",
            builtin("Int", Nullable),
            binary(
                amount(),
                "+",
                literal(StaticValue::Bool(true), builtin("Bool", NonNull)),
                int(),
            ),
        ),
        "sum_division_argument" => aggregate(
            "sum",
            builtin("Int", Nullable),
            binary(amount(), "/", tax(), int()),
        ),
        "sum_modulo_argument" => aggregate(
            "sum",
            builtin("Int", Nullable),
            binary(amount(), "%", tax(), int()),
        ),
        "sum_arbitrary_call_argument" => aggregate(
            "sum",
            builtin("Int", Nullable),
            binary(amount(), "+", call("len", int(), status()), int()),
        ),
        "count_division_argument" => aggregate("count", int(), binary(amount(), "/", tax(), int())),
        "count_distinct_binary_argument" => aggregate(
            "count_distinct",
            int(),
            binary(
                call("lower", text_unknown(), status()),
                "+",
                call("trim", text_unknown(), status()),
                text_unknown(),
            ),
        ),
        "decimal_literal_argument" => aggregate(
            "sum",
            builtin("Decimal", Nullable),
            binary(price(), "+", literal(StaticValue::Int(1), int()), decimal()),
        ),
        "decimal_float_multiplication_argument" => aggregate(
            "sum",
            builtin("Decimal", Nullable),
            binary(
                price(),
                "*",
                literal(StaticValue::Float(1.5), float()),
                decimal(),
            ),
        ),
        "mixed_decimal_float_argument" => aggregate(
            "sum",
            builtin("Decimal", Nullable),
            binary(
                price(),
                "+",
                literal(StaticValue::Float(1.5), float()),
                decimal(),
            ),
        ),
        other => panic!("Unknown malformed aggregate case: {other}"),
    }
}

/// tests/test_sql_numeric_literal_aggregate_sql.py::test_malformed_hand_built_numeric_literal_aggregate_ir_fails_closed
#[test]
fn test_malformed_hand_built_numeric_literal_aggregate_ir_fails_closed() {
    for (connector, emitter) in EMITTERS {
        let script_ir = compile(&source(
            &format!("{connector}.table"),
            "total = sum(amount)",
        ));
        let relation = single_relation(&script_ir);
        for case in [
            "sum_literal_argument",
            "avg_literal_binary_argument",
            "sum_bool_literal_argument",
            "sum_division_argument",
            "sum_modulo_argument",
            "sum_arbitrary_call_argument",
            "count_division_argument",
            "count_distinct_binary_argument",
            "decimal_literal_argument",
            "decimal_float_multiplication_argument",
            "mixed_decimal_float_argument",
        ] {
            let result =
                emit_with_projection(&script_ir, &relation, 0, malformed_aggregate(case), emitter);
            assert_fails_closed(&result, &format!("{connector} {case}"));
        }
    }
}
