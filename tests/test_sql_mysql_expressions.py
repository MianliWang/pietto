from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli_public
import pietto.sql as sql_api
import sys
from dataclasses import replace
from typing import cast
import pietto.sql.mysql_expressions as expression_module
from pietto.ir.model import (
    BinaryIR,
    CallIR,
    ExpressionIR,
    FieldRefIR,
    LiteralIR,
    MembershipIR,
    NullabilityIR,
    SourceSpan,
    StaticValue,
    SymbolId,
    SymbolNamespace,
    TypeKindIR,
    TypeRefIR,
)
from pietto.sql.mysql_expressions import render_mysql_expression
from pietto.sql.mysql_render import MySqlRenderError

SHAPE = (
    "shape T:\n"
    "    email: Text\n"
    "    age: Int\n"
    "    id: Int\n"
    "    count: Int\n"
    "    ratio: Float\n"
    "    deleted_at: Timestamp | None\n"
    "    at: Date\n"
    "    ts: Timestamp\n"
    "    unit: Text\n"
    'source t: T = mysql.table("t")\n'
)


def _emit(directory: Path, body: str) -> cli_public.Run:
    return cli_public.emit_sql(
        directory, SHAPE + "table q:\n    from t\n" + body, "mysql", "--format", "json"
    )


def _sql(directory: Path, body: str) -> str:
    run = _emit(directory, body)
    assert run.code == 0, run.out
    (artifact,) = run.json["artifacts"]
    return artifact["sql"]


def _selected(directory: Path, *items: str) -> str:
    return _sql(directory, "    select:\n" + "".join(f"        {i}\n" for i in items))


def _where(directory: Path, condition: str) -> str:
    return _sql(directory, f"    where {condition}\n    select:\n        id\n")


def test_approved_function_mappings_are_uppercase_and_recursive(
    tmp_path: Path,
) -> None:
    assert _selected(tmp_path, "a = lower(trim(email))", "b = len(email)") == (
        "SELECT\n    LOWER(TRIM(`email`)) AS `a`,\n"
        "    CHAR_LENGTH(`email`) AS `b`\nFROM `t`"
    )


# The checker refuses each shape before any backend sees it; the backend's own
# messages for hand-built IR are pietto-sql's handbuilt oracle records.
ROUND_HINT = (
    "Invalid arguments for function round: write round(value) with a Decimal or"
    " Float value, or round(value, digits) with a Decimal value and digits an Int"
    " literal from -30 to 30"
)
DATE_TRUNC_HINT = (
    'Invalid arguments for function date_trunc: write date_trunc("month", value)'
    ' with a Date or Timestamp value; the unit is a quoted "year", "month" or'
    ' "day", or for a Timestamp also "hour" or "minute"'
)


@pytest.mark.parametrize(
    ("expression", "message"),
    [
        pytest.param("round(ratio, 2)", ROUND_HINT, id="float-with-scale"),
        pytest.param("round(id)", ROUND_HINT, id="int"),
        pytest.param(
            "date_trunc()",
            "Invalid arguments for function date_trunc: expected 2, got 0",
            id="date-trunc-arity",
        ),
        pytest.param(
            'date_trunc("hour", at)', DATE_TRUNC_HINT, id="date-trunc-hour-of-a-date"
        ),
        pytest.param('date_trunc("week", ts)', DATE_TRUNC_HINT, id="date-trunc-week"),
        pytest.param(
            "date_trunc(unit, ts)", DATE_TRUNC_HINT, id="date-trunc-unit-field"
        ),
    ],
)
def test_mysql_refuses_unproven_function_shapes(
    expression: str, message: str, tmp_path: Path
) -> None:
    run = _emit(tmp_path, f"    select:\n        a = {expression}\n")

    assert run.code == 1
    assert run.json["artifacts"] == []
    assert [(d["code"], d["message"]) for d in run.json["diagnostics"]] == [
        ("PIE-S2104", message)
    ]


def test_q1_int_to_float_cast_uses_explicit_double(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = Float(id)") == (
        "SELECT\n    CAST(`id` AS DOUBLE) AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("operator", "expected"),
    [
        ("==", "`count` = 1"),
        ("!=", "`count` <> 1"),
        ("<", "`count` < 1"),
        ("<=", "`count` <= 1"),
        (">", "`count` > 1"),
        (">=", "`count` >= 1"),
    ],
)
def test_comparison_ir_maps_approved_operators(
    operator: str, expected: str, tmp_path: Path
) -> None:
    assert _where(tmp_path, f"count {operator} 1").endswith(f"\nWHERE {expected}")


@pytest.mark.parametrize(
    ("negated", "expected"),
    [
        (False, "`deleted_at` IS NULL"),
        (True, "`deleted_at` IS NOT NULL"),
    ],
)
def test_is_null_ir_renders_both_forms(
    negated: bool, expected: str, tmp_path: Path
) -> None:
    test = "is not None" if negated else "is None"
    assert _where(tmp_path, f"deleted_at {test}").endswith(f"\nWHERE {expected}")


def test_between_ir_renders_inclusive_predicate(tmp_path: Path) -> None:
    assert _where(tmp_path, "18 <= age <= 65") == (
        "SELECT\n    `id` AS `id`\nFROM `t`\nWHERE `age` BETWEEN 18 AND 65"
    )


@pytest.mark.parametrize(("operator", "expected"), [("+", "+1"), ("-", "-1")])
def test_unary_ir_renders_approved_operators(
    operator: str, expected: str, tmp_path: Path
) -> None:
    assert _selected(tmp_path, f"a = {operator}1") == (
        f"SELECT\n    {expected} AS `a`\nFROM `t`"
    )


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("1 + 2", "1 + 2"),
        ("1 - 2", "1 - 2"),
        ("1 * 2", "1 * 2"),
        # `/` of two Int values is integer division (PIE-S2106 warns at check).
        ("1 / 2", "1 DIV 2"),
        ("1 % 2", "1 % 2"),
        ("True and False", "TRUE AND FALSE"),
        ("True or False", "TRUE OR FALSE"),
    ],
)
def test_binary_ir_renders_approved_operators(
    expression: str, expected: str, tmp_path: Path
) -> None:
    assert _selected(tmp_path, f"a = {expression}") == (
        f"SELECT\n    {expected} AS `a`\nFROM `t`"
    )


def test_mysql_expression_renderer_stays_out_of_the_public_sql_api() -> None:
    assert "render_mysql_expression" not in sql_api.__all__


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


SPAN = SourceSpan(
    path="mysql-expressions.pietto",
    line=1,
    column=1,
    end_line=1,
    end_column=2,
)


UNKNOWN_TYPE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="<unknown>",
    canonical_name="<unknown>",
    kind=TypeKindIR.UNKNOWN,
    canonical_kind=TypeKindIR.UNKNOWN,
    nullability=NullabilityIR.UNKNOWN,
)


FLOAT_TYPE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Float",
    canonical_name="Float",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


INT_TYPE = TypeRefIR(
    symbol=None,
    canonical_symbol=None,
    declared_name="Int",
    canonical_name="Int",
    kind=TypeKindIR.BUILTIN,
    canonical_kind=TypeKindIR.BUILTIN,
    nullability=NullabilityIR.NON_NULL,
)


def _builtin_type(name: str, nullability: NullabilityIR) -> TypeRefIR:
    symbol = SymbolId(SymbolNamespace.TYPE, name)
    return TypeRefIR(
        symbol=symbol,
        canonical_symbol=symbol,
        declared_name=name,
        canonical_name=name,
        kind=TypeKindIR.BUILTIN,
        canonical_kind=TypeKindIR.BUILTIN,
        nullability=nullability,
    )


def _literal(value: StaticValue) -> LiteralIR:
    return LiteralIR(span=SPAN, value_type=UNKNOWN_TYPE, value=value)


def _field(
    name: str,
    *,
    qualifier: tuple[str, ...] = (),
) -> FieldRefIR:
    return FieldRefIR(
        span=SPAN,
        value_type=UNKNOWN_TYPE,
        name=name,
        qualifier=qualifier,
        field=None,
    )


def _call(callee: str, *arguments: ExpressionIR) -> CallIR:
    return CallIR(
        span=SPAN,
        value_type=UNKNOWN_TYPE,
        callee=callee,
        callee_symbol=SymbolId(SymbolNamespace.CALLABLE, callee),
        arguments=arguments,
    )


def test_concat_uses_mysql_concat() -> None:
    assert (
        render_mysql_expression(
            _call("concat", _field("code"), _literal("雪"), _literal(None))
        )
        == "CONCAT(`code`, '雪', NULL)"
    )
    with pytest.raises(MySqlRenderError, match="concat expects at least 2"):
        render_mysql_expression(_call("concat", _field("code")))


def test_lpad_keeps_a_longer_text_and_add_months_is_date_add() -> None:
    # MySQL LPAD truncates a longer text and is NULL for a negative width.
    code, width = _field("code"), _field("width")
    assert render_mysql_expression(_call("lpad", code, width, _literal("0"))) == (
        "CASE WHEN CHAR_LENGTH(`code`) >= `width` THEN `code` "
        "ELSE LPAD(`code`, `width`, '0') END"
    )
    assert render_mysql_expression(
        _call("add_months", _field("due"), _literal(-1))
    ) == ("DATE_ADD(`due`, INTERVAL -1 MONTH)")
    with pytest.raises(MySqlRenderError, match="one-character Text literal fill"):
        render_mysql_expression(_call("lpad", code, width, _field("fill")))


def test_same_value_is_the_parenthesised_null_safe_operator() -> None:
    assert (
        render_mysql_expression(_call("same_value", _field("code"), _literal("x")))
        == "(`code` <=> 'x')"
    )
    with pytest.raises(MySqlRenderError, match="same_value expects 2"):
        render_mysql_expression(_call("same_value", _field("code")))


def test_now_is_the_utc_statement_start_with_microseconds() -> None:
    # MySQL fixes UTC_TIMESTAMP(6) once per statement, whatever the session
    # time zone, as PostgreSQL's `statement_timestamp() AT TIME ZONE 'UTC'`.
    assert render_mysql_expression(_call("now")) == "UTC_TIMESTAMP(6)"
    assert render_mysql_expression(_call("date_of", _call("now"))) == (
        "DATE(UTC_TIMESTAMP(6))"
    )
    with pytest.raises(MySqlRenderError, match="now expects 0 argument"):
        render_mysql_expression(_call("now", _literal(1)))


def _typed_call(callee: str, type_name: str, *arguments: ExpressionIR) -> CallIR:
    return replace(
        _call(callee, *arguments),
        value_type=_builtin_type(type_name, NullabilityIR.NULLABLE),
    )


def _typed_field(name: str, type_name: str) -> FieldRefIR:
    return replace(
        _field(name), value_type=_builtin_type(type_name, NullabilityIR.NULLABLE)
    )


def _text(value: str) -> LiteralIR:
    return replace(
        _literal(value), value_type=_builtin_type("Text", NullabilityIR.NON_NULL)
    )


def test_mysql_rounds_a_float_half_away_from_zero_without_round() -> None:
    expression = _typed_call("round", "Float", _typed_field("ratio", "Float"))

    # MySQL ROUND of a DOUBLE may round half to even, so Pietto never uses it.
    assert render_mysql_expression(expression) == (
        "CASE WHEN ABS(`ratio` - TRUNCATE(`ratio`, 0)) >= 0.5 THEN "
        "TRUNCATE(`ratio`, 0) + CASE WHEN `ratio` < 0 THEN -1.0 ELSE 1.0 END "
        "ELSE TRUNCATE(`ratio`, 0) END"
    )


def test_mysql_round_float_refuses_float_arithmetic_without_a_double_operand() -> None:
    def float_op(left: ExpressionIR, operator: str, right: ExpressionIR) -> BinaryIR:
        float_type = _builtin_type("Float", NullabilityIR.NULLABLE)
        return BinaryIR(
            span=SPAN, value_type=float_type, left=left, operator=operator, right=right
        )

    ratio = _typed_field("ratio", "Float")
    amount = _typed_field("amount", "Int")
    half = replace(_literal(0.5), value_type=FLOAT_TYPE)
    tiny = replace(_literal(1e-17), value_type=FLOAT_TYPE)

    # PostgreSQL computes 0.5 - 1e-17 and amount + 0.5 - 1e-17 exactly as
    # numeric and rounds them to 0 at amount 0; MySQL reads 1e-17 as a
    # DOUBLE, gets 0.5 and would round it to 1.
    for value in (
        float_op(half, "-", tiny),
        float_op(ratio, "-", float_op(half, "-", tiny)),
        float_op(float_op(amount, "+", half), "-", tiny),
        float_op(float_op(amount, "*", tiny), "+", half),
        float_op(amount, "/", half),
    ):
        with pytest.raises(MySqlRenderError) as raised:
            render_mysql_expression(_typed_call("round", "Float", value))
        assert str(raised.value) == (
            "MySQL function round(Float) supports Float arithmetic only with a "
            "DOUBLE operand"
        )
    # Beside a DOUBLE, each operand is read as a DOUBLE on both targets.
    for value, text in (
        (float_op(ratio, "-", tiny), "(`ratio` - 1e-17)"),
        (
            float_op(float_op(amount, "+", ratio), "-", tiny),
            "((`amount` + `ratio`) - 1e-17)",
        ),
        (
            float_op(amount, "/", _typed_call("nullif", "Float", ratio, half)),
            "(`amount` / NULLIF(`ratio`, 0.5))",
        ),
    ):
        assert render_mysql_expression(_typed_call("round", "Float", value)).startswith(
            f"CASE WHEN ABS({text} - TRUNCATE({text}, 0))"
        )


@pytest.mark.parametrize(
    ("type_name", "unit", "expected"),
    [
        ("Date", "year", "DATE_SUB(`at`, INTERVAL (DAYOFYEAR(`at`) - 1) DAY)"),
        ("Date", "month", "DATE_SUB(`at`, INTERVAL (DAYOFMONTH(`at`) - 1) DAY)"),
        ("Date", "day", "`at`"),
        (
            "Timestamp",
            "year",
            "CAST(TIMESTAMP(DATE_SUB(DATE(`at`), INTERVAL (DAYOFYEAR(`at`) - 1) DAY))"
            " AS DATETIME(6))",
        ),
        (
            "Timestamp",
            "month",
            "CAST(TIMESTAMP(DATE_SUB(DATE(`at`), INTERVAL (DAYOFMONTH(`at`) - 1) DAY))"
            " AS DATETIME(6))",
        ),
        ("Timestamp", "day", "CAST(TIMESTAMP(DATE(`at`)) AS DATETIME(6))"),
        (
            "Timestamp",
            "hour",
            "CAST(TIMESTAMP(DATE(`at`), MAKETIME(HOUR(`at`), 0, 0)) AS DATETIME(6))",
        ),
        (
            "Timestamp",
            "minute",
            "CAST(TIMESTAMP(DATE(`at`), MAKETIME(HOUR(`at`), MINUTE(`at`), 0))"
            " AS DATETIME(6))",
        ),
    ],
)
def test_mysql_truncates_a_date_or_timestamp_from_its_parts(
    type_name: str, unit: str, expected: str
) -> None:
    """A Timestamp is cast to DATETIME(6), its MySQL type: TIMESTAMP() alone
    has no fractional seconds digits."""

    expression = _typed_call(
        "date_trunc", type_name, _text(unit), _typed_field("at", type_name)
    )

    assert render_mysql_expression(expression) == expected


def test_mysql_date_trunc_repeats_its_value_only_without_another_date_trunc() -> None:
    """Each unit but day repeats its value, so nested date_trunc calls would
    grow the SQL exponentially; only a day truncation holds another."""

    minute = _typed_call(
        "date_trunc", "Timestamp", _text("minute"), _typed_field("at", "Timestamp")
    )

    assert render_mysql_expression(
        _typed_call("date_trunc", "Timestamp", _text("day"), minute)
    ) == (
        "CAST(TIMESTAMP(DATE(CAST(TIMESTAMP(DATE(`at`), "
        "MAKETIME(HOUR(`at`), MINUTE(`at`), 0)) AS DATETIME(6)))) AS DATETIME(6))"
    )
    with pytest.raises(MySqlRenderError) as raised:
        render_mysql_expression(
            _typed_call(
                "date_trunc",
                "Timestamp",
                _text("hour"),
                _typed_call("date_trunc", "Timestamp", _text("day"), minute),
            )
        )
    assert str(raised.value) == (
        "MySQL function date_trunc with unit hour repeats its value, which must "
        "not hold another date_trunc"
    )


def test_mysql_round_float_decides_a_deep_float_expression_without_recursion() -> None:
    float_type = _builtin_type("Float", NullabilityIR.NULLABLE)
    exact = replace(_literal(0.5), value_type=FLOAT_TYPE)
    double = _typed_field("ratio", "Float")
    for leaf, inexact in ((double, False), (exact, True)):
        value: ExpressionIR = leaf
        for _ in range(sys.getrecursionlimit() + 10):
            value = BinaryIR(
                span=SPAN, value_type=float_type, left=value, operator="+", right=exact
            )

        assert expression_module.is_mysql_double(value) is not inexact
        assert expression_module.has_inexact_float_arithmetic(value) is inexact


@pytest.mark.parametrize(
    ("expression", "message"),
    [
        pytest.param(
            _typed_call(
                "round",
                "Float",
                _typed_field("ratio", "Float"),
                replace(_literal(2), value_type=INT_TYPE),
            ),
            "MySQL function round(Float) expects 1 argument",
            id="float-with-scale",
        ),
        pytest.param(
            _typed_call("round", "Int", _typed_field("id", "Int")),
            "MySQL supports round only for Decimal and Float",
            id="int",
        ),
        pytest.param(
            _typed_call("date_trunc", "Date"),
            "MySQL function date_trunc expects 2 argument(s)",
            id="date-trunc-arity",
        ),
        pytest.param(
            _typed_call(
                "date_trunc", "Date", _text("hour"), _typed_field("at", "Date")
            ),
            "MySQL function date_trunc unit is unsupported",
            id="date-trunc-hour-of-a-date",
        ),
        pytest.param(
            _typed_call(
                "date_trunc",
                "Timestamp",
                _text("week"),
                _typed_field("at", "Timestamp"),
            ),
            "MySQL function date_trunc unit is unsupported",
            id="date-trunc-week",
        ),
        pytest.param(
            _typed_call(
                "date_trunc",
                "Timestamp",
                _typed_field("unit", "Text"),
                _typed_field("at", "Timestamp"),
            ),
            "MySQL function date_trunc unit must be a Text literal",
            id="date-trunc-unit-field",
        ),
        pytest.param(
            _typed_call(
                "date_trunc", "Date", _text("day"), _typed_field("at", "Timestamp")
            ),
            "MySQL function date_trunc has an invalid typed shape",
            id="date-trunc-type-mismatch",
        ),
    ],
)
def test_mysql_refuses_unproven_function_shapes_forge(
    expression: ExpressionIR, message: str
) -> None:
    with pytest.raises(MySqlRenderError) as raised:
        render_mysql_expression(expression)

    assert str(raised.value) == message


@pytest.mark.parametrize(
    ("negated", "expected"),
    [(False, "FALSE"), (True, "TRUE")],
)
def test_q1_empty_membership_is_a_checked_boolean_constant(
    negated: bool,
    expected: str,
) -> None:
    expression = MembershipIR(
        span=SPAN,
        value_type=UNKNOWN_TYPE,
        value=_field("id"),
        options=(),
        negated=negated,
    )

    assert render_mysql_expression(expression) == expected
    with pytest.raises(MySqlRenderError):
        render_mysql_expression(
            MembershipIR(
                span=SPAN,
                value_type=UNKNOWN_TYPE,
                value=_call("unknown", _literal(1)),
                options=(),
                negated=negated,
            )
        )


@pytest.mark.parametrize(
    ("type_name", "target"), [("Timestamp", "DATETIME(6)"), ("Date", "DATE")]
)
def test_a_temporal_nullif_casts_its_text_back_to_its_type(
    type_name: str, target: str
) -> None:
    """MySQL types a NULLIF of DATETIME or DATE values as VARCHAR, and reads
    it as a number in some places that need a temporal: a DATETIME rounded to
    the second in `hour` or a comparison with a field; a DATE of the years
    1-99 with a two-digit year in `year`, `date_trunc`, `add_months` or a
    comparison with a field, and one of the years 100-999 as no date in
    `date_trunc` or `add_months`. The text it returns is exact."""
    call = _typed_call(
        "nullif", type_name, _typed_field("a", type_name), _typed_field("b", type_name)
    )

    assert render_mysql_expression(call) == (
        f"CAST(CAST(NULLIF(`a`, `b`) AS CHAR) AS {target})"
    )
    text = _typed_call("nullif", "Text", _typed_field("a", "Text"), _text("x"))
    assert render_mysql_expression(text) == "NULLIF(`a`, 'x')"


def test_division_renders_sql_division_without_a_cast() -> None:
    left = FieldRefIR(
        span=SPAN, value_type=INT_TYPE, name="n", qualifier=(), field=None
    )
    right = LiteralIR(span=SPAN, value_type=INT_TYPE, value=2)
    integer = BinaryIR(
        span=SPAN, value_type=INT_TYPE, left=left, operator="/", right=right
    )

    assert render_mysql_expression(integer) == "`n` DIV 2"
    for other in (
        replace(
            integer, value_type=FLOAT_TYPE, left=replace(left, value_type=FLOAT_TYPE)
        ),
        replace(integer, value_type=UNKNOWN_TYPE),
        replace(integer, left=_field("n")),
    ):
        assert render_mysql_expression(other) == "`n` / 2"


def test_float_remainder_never_reaches_the_single_file_mysql_renderer() -> None:
    expression = BinaryIR(
        span=SPAN,
        value_type=FLOAT_TYPE,
        left=_typed_field("ratio", "Float"),
        operator="%",
        right=LiteralIR(span=SPAN, value_type=FLOAT_TYPE, value=0.1),
    )

    with pytest.raises(MySqlRenderError, match="Float remainder is not qualified"):
        render_mysql_expression(expression)


@pytest.mark.parametrize(
    "expression",
    [
        _call("matches", _field("email"), _literal("@")),
        _call("unknown", _literal(1)),
        _call("lower", _literal("a"), _literal("b")),
        CallIR(
            span=SPAN,
            value_type=UNKNOWN_TYPE,
            callee="lower",
            callee_symbol=None,
            arguments=(_literal("a"),),
        ),
        CallIR(
            span=SPAN,
            value_type=UNKNOWN_TYPE,
            callee="lower",
            callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "upper"),
            arguments=(_literal("a"),),
        ),
        BinaryIR(
            span=SPAN,
            value_type=UNKNOWN_TYPE,
            left=_literal(1),
            operator="^",
            right=_literal(2),
        ),
        ExpressionIR(span=SPAN, value_type=UNKNOWN_TYPE),
        LiteralIR(
            span=SPAN,
            value_type=UNKNOWN_TYPE,
            value=cast(StaticValue, object()),
        ),
    ],
)
def test_unsupported_expressions_fail_closed(expression: ExpressionIR) -> None:
    with pytest.raises(MySqlRenderError):
        render_mysql_expression(expression)
