from __future__ import annotations


from pietto.ir import (
    AggregateCallIR,
    ComparisonIR,
    FieldId,
    FieldRefIR,
    LiteralIR,
    NullabilityIR,
    RelationIR,
    RelationKindIR,
    RelationSourceIR,
    ResultPredicateIR,
    RowSchemaIR,
    SourceSpan,
    SymbolId,
    SymbolNamespace,
    TypeKindIR,
    TypeRefIR,
)

SPAN = SourceSpan(
    path="phase25-satisfying-ir.pietto",
    line=1,
    column=1,
    end_line=1,
    end_column=2,
)
ORDERS = SymbolId(SymbolNamespace.RELATION, "orders")
INT_NON_NULL = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
INT_NULLABLE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NULLABLE,
)
TEXT_NON_NULL = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Text",
    canonical_name="Text",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
BOOL_NON_NULL = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Bool",
    canonical_name="Bool",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


def test_constructed_ir_fixture_models_aggregate_alias_normalization_shape() -> None:
    """Constructed IR preserves the same normalized aggregate predicate shape."""

    predicate = ResultPredicateIR(expression=_amount_sum_gt_1000(), span=SPAN)
    relation = _constructed_relation(predicate)

    assert relation.result_predicate is predicate
    result_predicate = relation.result_predicate
    assert result_predicate is not None
    assert result_predicate is predicate
    expression = result_predicate.expression
    assert isinstance(expression, ComparisonIR)
    left = expression.left
    assert isinstance(left, AggregateCallIR)
    assert left.function == "sum"
    assert len(left.arguments) == 1
    argument = left.arguments[0]
    assert isinstance(argument, FieldRefIR)
    assert argument.name == "amount"
    assert argument.field == FieldId(owner=ORDERS, name="amount")
    assert not (isinstance(left, FieldRefIR) and left.name == "total_amount")


def test_constructed_ir_fixture_models_group_key_alias_normalization_shape() -> None:
    """Constructed IR preserves the same normalized group-key predicate shape."""

    predicate = ResultPredicateIR(expression=_region_ne_test(), span=SPAN)
    relation = _constructed_relation(predicate)

    assert relation.result_predicate is predicate
    result_predicate = relation.result_predicate
    assert result_predicate is not None
    assert result_predicate is predicate
    expression = result_predicate.expression
    assert isinstance(expression, ComparisonIR)
    left = expression.left
    assert isinstance(left, FieldRefIR)
    assert left.name == "region"
    assert left.name != "r"
    assert left.field == FieldId(owner=ORDERS, name="region")


def _amount_sum_gt_1000() -> ComparisonIR:
    return ComparisonIR(
        left=AggregateCallIR(
            function="sum",
            arguments=(
                FieldRefIR(
                    name="amount",
                    qualifier=(),
                    field=FieldId(owner=ORDERS, name="amount"),
                    span=SPAN,
                    value_type=INT_NON_NULL,
                ),
            ),
            span=SPAN,
            value_type=INT_NULLABLE,
        ),
        operator=">",
        right=LiteralIR(value=1000, span=SPAN, value_type=INT_NON_NULL),
        span=SPAN,
        value_type=BOOL_NON_NULL,
    )


def _region_ne_test() -> ComparisonIR:
    return ComparisonIR(
        left=FieldRefIR(
            name="region",
            qualifier=(),
            field=FieldId(owner=ORDERS, name="region"),
            span=SPAN,
            value_type=TEXT_NON_NULL,
        ),
        operator="!=",
        right=LiteralIR(value="test", span=SPAN, value_type=TEXT_NON_NULL),
        span=SPAN,
        value_type=BOOL_NON_NULL,
    )


def _constructed_relation(predicate: ResultPredicateIR) -> RelationIR:
    return RelationIR(
        symbol=SymbolId(SymbolNamespace.RELATION, "revenue"),
        name="revenue",
        kind=RelationKindIR.TABLE,
        source=RelationSourceIR(target=ORDERS, name="orders", span=SPAN),
        filter=None,
        projections=(),
        row_schema=RowSchemaIR(fields=()),
        span=SPAN,
        result_predicate=predicate,
    )
