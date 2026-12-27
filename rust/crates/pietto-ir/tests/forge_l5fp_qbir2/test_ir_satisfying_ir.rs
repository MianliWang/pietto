//! tests/test_ir_satisfying_ir.py (lane l5orphans): the constructed-IR rows, built from the
//! Python module's own records (`SPAN`, `ORDERS`, the builtin type references).

use std::sync::Arc;

use pietto_ir::ir::model::{
    AggregateCallIR, ComparisonIR, ExpressionIR, FieldId, FieldRefIR, LiteralIR, NullabilityIR,
    RelationIR, RelationKindIR, RelationSourceIR, ResultPredicateIR, RowSchemaIR, SourceSpan,
    StaticValue, SymbolId, SymbolNamespace, TypeKindIR, TypeRefIR,
};
use pyvalue::PyStr;

/// `SPAN`.
fn span() -> Arc<SourceSpan> {
    Arc::new(SourceSpan {
        path: Some(PyStr::from("phase25-satisfying-ir.pietto")),
        line: 1,
        column: 1,
        end_line: 1,
        end_column: 2,
    })
}

/// `ORDERS`.
fn orders() -> Arc<SymbolId> {
    Arc::new(SymbolId {
        namespace: SymbolNamespace::Relation,
        name: "orders".to_owned(),
    })
}

/// `INT_NON_NULL`, `INT_NULLABLE`, `TEXT_NON_NULL`, `BOOL_NON_NULL`.
fn builtin(name: &str, nullability: NullabilityIR) -> Arc<TypeRefIR> {
    Arc::new(TypeRefIR {
        symbol: None,
        canonical_symbol: None,
        declared_name: name.to_owned(),
        canonical_name: name.to_owned(),
        kind: TypeKindIR::Builtin,
        canonical_kind: TypeKindIR::Builtin,
        nullability,
        digits: Default::default(),
    })
}

/// `FieldRefIR(name=name, qualifier=(), field=FieldId(owner=ORDERS, name=name), ...)`.
fn field(name: &str, value_type: Arc<TypeRefIR>) -> ExpressionIR {
    ExpressionIR::FieldRefIR(Arc::new(FieldRefIR {
        span: span(),
        value_type,
        name: name.to_owned(),
        qualifier: Vec::new(),
        field: Some(field_id(name)),
    }))
}

/// `FieldId(owner=ORDERS, name=name)`.
fn field_id(name: &str) -> Arc<FieldId> {
    Arc::new(FieldId {
        owner: Some(orders()),
        name: name.to_owned(),
        input: None,
    })
}

/// `ComparisonIR(left=left, operator=operator, right=LiteralIR(value=..., ...), ...)`.
fn comparison(
    left: ExpressionIR,
    operator: &str,
    value: StaticValue,
    ty: Arc<TypeRefIR>,
) -> ExpressionIR {
    ExpressionIR::ComparisonIR(Arc::new(ComparisonIR {
        span: span(),
        value_type: builtin("Bool", NullabilityIR::NonNull),
        left,
        operator: operator.to_owned(),
        right: ExpressionIR::LiteralIR(Arc::new(LiteralIR {
            span: span(),
            value_type: ty,
            value,
        })),
    }))
}

/// `_amount_sum_gt_1000()`.
fn amount_sum_gt_1000() -> ExpressionIR {
    let sum = ExpressionIR::AggregateCallIR(Arc::new(AggregateCallIR {
        or_zero: false,
        span: span(),
        value_type: builtin("Int", NullabilityIR::Nullable),
        function: "sum".to_owned(),
        arguments: vec![field("amount", builtin("Int", NullabilityIR::NonNull))],
        order_by: Vec::new(),
    }));
    comparison(
        sum,
        ">",
        StaticValue::Int(1000),
        builtin("Int", NullabilityIR::NonNull),
    )
}

/// `_region_ne_test()`.
fn region_ne_test() -> ExpressionIR {
    let text = builtin("Text", NullabilityIR::NonNull);
    comparison(
        field("region", text.clone()),
        "!=",
        StaticValue::Str("test".into()),
        text,
    )
}

/// `_constructed_relation(predicate)` (`RelationIR.__post_init__` runs, as in Python).
fn constructed_relation(predicate: Arc<ResultPredicateIR>) -> RelationIR {
    let relation = RelationIR {
        symbol: Arc::new(SymbolId {
            namespace: SymbolNamespace::Relation,
            name: "revenue".to_owned(),
        }),
        name: "revenue".to_owned(),
        kind: RelationKindIR::Table,
        source: Arc::new(RelationSourceIR {
            target: orders(),
            name: "orders".to_owned(),
            span: span(),
        }),
        filter: None,
        distinct: None,
        projections: Vec::new(),
        row_schema: Arc::new(RowSchemaIR {
            fields: Vec::new(),
            is_unknown: false,
        }),
        span: span(),
        order_by: Vec::new(),
        limit: None,
        group_keys: Vec::new(),
        grouping_sets: Vec::new(),
        result_predicate: Some(predicate),
        qualify: None,
        named_windows: Vec::new(),
        inputs: Vec::new(),
        joins: Vec::new(),
        set: None,
    };
    relation.__post_init__().expect("a valid relation");
    relation
}

/// The relation's result predicate, which is `predicate` itself.
fn kept(relation: &RelationIR, predicate: &Arc<ResultPredicateIR>) -> ExpressionIR {
    let result_predicate = relation
        .result_predicate
        .as_ref()
        .expect("a result predicate");
    assert!(Arc::ptr_eq(result_predicate, predicate));
    result_predicate.expression.clone()
}

/// tests/test_ir_satisfying_ir.py::test_constructed_ir_fixture_models_aggregate_alias_normalization_shape
#[test]
fn test_constructed_ir_fixture_models_aggregate_alias_normalization_shape() {
    let predicate = Arc::new(ResultPredicateIR {
        expression: amount_sum_gt_1000(),
        span: span(),
    });
    let relation = constructed_relation(predicate.clone());
    let ExpressionIR::ComparisonIR(expression) = kept(&relation, &predicate) else {
        panic!("not a comparison")
    };
    let ExpressionIR::AggregateCallIR(left) = &expression.left else {
        panic!("not an aggregate call")
    };
    assert_eq!(left.function, "sum");
    assert_eq!(left.arguments.len(), 1);
    let ExpressionIR::FieldRefIR(argument) = &left.arguments[0] else {
        panic!("not a field reference")
    };
    assert_eq!(argument.name, "amount");
    assert_eq!(argument.field, Some(field_id("amount")));
}

/// tests/test_ir_satisfying_ir.py::test_constructed_ir_fixture_models_group_key_alias_normalization_shape
#[test]
fn test_constructed_ir_fixture_models_group_key_alias_normalization_shape() {
    let predicate = Arc::new(ResultPredicateIR {
        expression: region_ne_test(),
        span: span(),
    });
    let relation = constructed_relation(predicate.clone());
    let ExpressionIR::ComparisonIR(expression) = kept(&relation, &predicate) else {
        panic!("not a comparison")
    };
    let ExpressionIR::FieldRefIR(left) = &expression.left else {
        panic!("not a field reference")
    };
    assert_eq!(left.name, "region");
    assert_ne!(left.name, "r");
    assert_eq!(left.field, Some(field_id("region")));
}
