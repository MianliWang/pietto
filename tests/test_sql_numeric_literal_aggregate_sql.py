from __future__ import annotations

from collections.abc import Callable
from dataclasses import replace

import pytest

from pietto.errors import Severity
from pietto.ir import (
    AggregateCallIR,
    BinaryIR,
    CallIR,
    ExpressionIR,
    FieldId,
    FieldRefIR,
    LiteralIR,
    NullabilityIR,
    RelationIR,
    ScriptIR,
    SourceSpan,
    SymbolId,
    SymbolNamespace,
    TypeKindIR,
    TypeRefIR,
    build_ir,
)
from pietto.ir.model import StaticValue
from pietto.parser_api import parse_source
from pietto.semantic import analyze
from pietto.sql import SqlResult, emit_postgres_sql
from pietto.sql.mysql import emit_mysql_sql

SPAN = SourceSpan(
    path="phase28-numeric-literal-aggregate-sql.pietto",
    line=1,
    column=1,
    end_line=1,
    end_column=2,
)
OWNER = SymbolId(SymbolNamespace.RELATION, "orders")
INT_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Int"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Int"),
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
INT_NULLABLE = replace(INT_NON_NULL, nullability=NullabilityIR.NULLABLE)
FLOAT_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Float"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Float"),
    declared_name="Float",
    canonical_name="Float",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
FLOAT_NULLABLE = replace(FLOAT_NON_NULL, nullability=NullabilityIR.NULLABLE)
DECIMAL_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Decimal"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Decimal"),
    declared_name="Decimal",
    canonical_name="Decimal",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
DECIMAL_NULLABLE = replace(DECIMAL_NON_NULL, nullability=NullabilityIR.NULLABLE)
TEXT_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Text"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Text"),
    declared_name="Text",
    canonical_name="Text",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)
TEXT_UNKNOWN = replace(TEXT_NON_NULL, nullability=NullabilityIR.UNKNOWN)
BOOL_NON_NULL = TypeRefIR(
    symbol=SymbolId(SymbolNamespace.TYPE, "Bool"),
    canonical_symbol=SymbolId(SymbolNamespace.TYPE, "Bool"),
    declared_name="Bool",
    canonical_name="Bool",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)

BASE_SHAPE = (
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float\n"
    "    price: Decimal\n"
    "    discount: Decimal\n"
    "    active: Bool\n"
)


@pytest.mark.parametrize(
    ("connector", "emitter"),
    [
        ("postgres.table", emit_postgres_sql),
        ("mysql.table", emit_mysql_sql),
    ],
)
@pytest.mark.parametrize(
    "case",
    [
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
    ],
)
def test_malformed_hand_built_numeric_literal_aggregate_ir_fails_closed(
    connector: str,
    emitter: Callable[[ScriptIR], SqlResult],
    case: str,
) -> None:
    script_ir = _compile(_source(connector, "total = sum(amount)"))
    relation = _single_relation(script_ir)
    projection = relation.projections[0]
    bad_relation = replace(
        relation,
        projections=(replace(projection, expression=_malformed_aggregate(case)),),
    )
    definitions = tuple(
        bad_relation if definition is relation else definition
        for definition in script_ir.definitions
    )

    result = emitter(ScriptIR(definitions=definitions))

    assert result.artifacts == ()
    assert len(result.diagnostics) == 1
    assert result.diagnostics[0].code == "PIE-B1000"
    assert result.diagnostics[0].severity is Severity.ERROR


def _source(
    connector: str,
    select_body: str,
    *,
    table_name: str = "orders",
    grouped: bool = False,
    satisfying: str | None = None,
    order_by: tuple[str, ...] = (),
    limit: str | None = None,
) -> str:
    group_block = "    group by:\n        region\n" if grouped else ""
    satisfying_block = (
        f"    having:\n        {satisfying}\n" if satisfying is not None else ""
    )
    order_block = ""
    if order_by:
        order_items = "".join(f"        {item}\n" for item in order_by)
        order_block = f"    order by:\n{order_items}"
    limit_block = "" if limit is None else f"    limit {limit}\n"
    return (
        BASE_SHAPE + f'source orders: Order = {connector}("{table_name}")\n'
        "table aggregate_stats:\n"
        "    from orders\n"
        f"{group_block}"
        "    select:\n"
        f"        {select_body}\n"
        f"{satisfying_block}"
        f"{order_block}"
        f"{limit_block}"
    )


def _compile(source: str) -> ScriptIR:
    parse_result = parse_source(source)
    assert parse_result.diagnostics == ()
    assert parse_result.ast is not None

    semantic_result = analyze(parse_result.ast)
    assert all(
        diagnostic.severity is not Severity.ERROR
        for diagnostic in semantic_result.diagnostics
    )

    ir_result = build_ir(parse_result.ast, semantic_result.model)
    assert ir_result.diagnostics == ()
    assert ir_result.ir is not None
    return ir_result.ir


def _single_relation(script_ir: ScriptIR) -> RelationIR:
    relations = [
        definition
        for definition in script_ir.definitions
        if isinstance(definition, RelationIR)
    ]
    assert len(relations) == 1
    return relations[0]


def _malformed_aggregate(case: str) -> AggregateCallIR:
    amount = _field("amount", INT_NON_NULL)
    tax = _field("tax", INT_NON_NULL)
    price = _field("price", DECIMAL_NON_NULL)
    status = _field("status", TEXT_NON_NULL)

    if case == "sum_literal_argument":
        return _aggregate("sum", INT_NULLABLE, _literal(1, INT_NON_NULL))
    if case == "avg_literal_binary_argument":
        return _aggregate(
            "avg",
            FLOAT_NULLABLE,
            _binary(
                _literal(1.5, FLOAT_NON_NULL),
                "+",
                _literal(2, INT_NON_NULL),
                FLOAT_NON_NULL,
            ),
        )
    if case == "sum_bool_literal_argument":
        return _aggregate(
            "sum",
            INT_NULLABLE,
            _binary(amount, "+", _literal(True, BOOL_NON_NULL), INT_NON_NULL),
        )
    if case == "sum_division_argument":
        return _aggregate("sum", INT_NULLABLE, _binary(amount, "/", tax, INT_NON_NULL))
    if case == "sum_modulo_argument":
        return _aggregate("sum", INT_NULLABLE, _binary(amount, "%", tax, INT_NON_NULL))
    if case == "sum_arbitrary_call_argument":
        return _aggregate(
            "sum",
            INT_NULLABLE,
            _binary(amount, "+", _call("len", INT_NON_NULL, status), INT_NON_NULL),
        )
    if case == "count_division_argument":
        return _aggregate(
            "count", INT_NON_NULL, _binary(amount, "/", tax, INT_NON_NULL)
        )
    if case == "count_distinct_binary_argument":
        return _aggregate(
            "count_distinct",
            INT_NON_NULL,
            _binary(
                _call("lower", TEXT_UNKNOWN, status),
                "+",
                _call("trim", TEXT_UNKNOWN, status),
                TEXT_UNKNOWN,
            ),
        )
    if case == "decimal_literal_argument":
        return _aggregate(
            "sum",
            DECIMAL_NULLABLE,
            _binary(price, "+", _literal(1, INT_NON_NULL), DECIMAL_NON_NULL),
        )
    if case == "decimal_float_multiplication_argument":
        return _aggregate(
            "sum",
            DECIMAL_NULLABLE,
            _binary(price, "*", _literal(1.5, FLOAT_NON_NULL), DECIMAL_NON_NULL),
        )
    if case == "mixed_decimal_float_argument":
        return _aggregate(
            "sum",
            DECIMAL_NULLABLE,
            _binary(price, "+", _literal(1.5, FLOAT_NON_NULL), DECIMAL_NON_NULL),
        )
    raise AssertionError(f"Unknown malformed aggregate case: {case}")


def _aggregate(
    function: str,
    value_type: TypeRefIR,
    *arguments: ExpressionIR,
) -> AggregateCallIR:
    return AggregateCallIR(
        span=SPAN,
        value_type=value_type,
        function=function,
        arguments=arguments,
    )


def _field(
    name: str,
    value_type: TypeRefIR,
    *,
    qualifier: tuple[str, ...] = (),
    resolved: bool = True,
) -> FieldRefIR:
    return FieldRefIR(
        span=SPAN,
        value_type=value_type,
        name=name,
        qualifier=qualifier,
        field=FieldId(owner=OWNER, name=name) if resolved else None,
    )


def _literal(value: StaticValue, value_type: TypeRefIR) -> LiteralIR:
    return LiteralIR(span=SPAN, value_type=value_type, value=value)


def _call(
    callee: str,
    value_type: TypeRefIR,
    *arguments: ExpressionIR,
) -> CallIR:
    return CallIR(
        span=SPAN,
        value_type=value_type,
        callee=callee,
        callee_symbol=SymbolId(SymbolNamespace.CALLABLE, callee),
        arguments=arguments,
    )


def _binary(
    left: ExpressionIR,
    operator: str,
    right: ExpressionIR,
    value_type: TypeRefIR,
) -> BinaryIR:
    return BinaryIR(
        span=SPAN,
        value_type=value_type,
        left=left,
        operator=operator,
        right=right,
    )
