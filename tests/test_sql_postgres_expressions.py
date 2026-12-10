"""PostgreSQL scalar expression SQL through the public single-file CLI.

The capability tables name these tests as the evidence of each rendering
(`tests/test_sql_postgres_expressions.py`), so each keeps its name and asserts
the emitted `SELECT` items of `pietto emit-sql FILE --dialect postgres`.
"""

from __future__ import annotations

import contextlib
import io
from dataclasses import replace
from pathlib import Path

import pytest

from pietto import cli
from pietto.ir.model import (
    BinaryIR,
    CallIR,
    ConditionalIR,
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
    UnaryIR,
)
from pietto.sql.expressions import (
    render_expression_sql,
)

HEADER = """shape Row:
    id: Int
    email: Text
    code: Text | None
    width: Int
    count: Int
    age: Int
    active: Bool
    done: Bool
    deleted_at: Timestamp | None
    amount: Decimal(9, 2) | None
    ratio: Float | None
    opened_on: Date | None
    opened_at: Timestamp | None
    due: Date
source rows: Row = postgres.table("rows")
query q:
    from rows
"""


def _emit(
    tmp_path: Path, *items: str, where: str | None = None
) -> tuple[int, str, str]:
    source = HEADER + (f"    where {where}\n" if where else "") + "    select:\n"
    source += "".join(f"        {item}\n" for item in items)
    path = tmp_path / "expressions.pietto"
    path.write_text(source, encoding="utf-8")
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(["emit-sql", str(path), "--dialect", "postgres"])
    return code, out.getvalue(), err.getvalue()


def _selected(tmp_path: Path, *items: str, where: str | None = None) -> list[str]:
    """The SELECT list's rendered items, without their aliases."""
    code, out, err = _emit(tmp_path, *items, where=where)
    assert (code, err) == (0, ""), err
    lines = out.splitlines()
    start = lines.index("SELECT") + 1
    end = next(i for i, line in enumerate(lines) if line.startswith("FROM "))
    rendered = [line.strip().removesuffix(",") for line in lines[start:end]]
    names = [item.split(" = ", 1)[0] for item in items]
    for line, name in zip(rendered, names, strict=True):
        assert line.endswith(f' AS "{name}"'), line
    return [
        line.removesuffix(f' AS "{name}"')
        for line, name in zip(rendered, names, strict=True)
    ]


def _where(tmp_path: Path, condition: str) -> str:
    code, out, err = _emit(tmp_path, "id", where=condition)
    assert (code, err) == (0, ""), err
    (line,) = [line for line in out.splitlines() if line.startswith("WHERE ")]
    return line.removeprefix("WHERE ").removesuffix(";")


def test_lower_and_trim_calls_render_recursively(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = lower(trim(email))") == ['lower(trim("email"))']


def test_concat_uses_the_null_propagating_postgres_operator(tmp_path: Path) -> None:
    # PostgreSQL concat() skips NULL arguments; Pietto concat is NULL then.
    assert _selected(
        tmp_path, 'a = concat(code, "-")', 'b = concat("雪", lower(email), code)'
    ) == ["(\"code\" || '-')", '(\'雪\' || lower("email") || "code")']


def test_lpad_never_truncates_and_add_months_clamps(tmp_path: Path) -> None:
    # PostgreSQL lpad() truncates a longer text; Pietto's lpad keeps it, and a
    # date plus months is clamped to the end of a shorter month.
    assert _selected(
        tmp_path, 'a = lpad(email, width, "0")', "b = add_months(due, 1)"
    ) == [
        'CASE WHEN length("email") >= "width" THEN "email" '
        'ELSE lpad("email", CAST("width" AS integer), \'0\') END',
        'CAST(("due" + make_interval(months => CAST(1 AS integer))) AS date)',
    ]


def test_len_call_uses_postgres_length(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = len(email)") == ['CAST(length("email") AS bigint)']


def test_matches_call_uses_postgres_regex_operator(tmp_path: Path) -> None:
    assert _where(tmp_path, 'matches(email, ".+@.+")') == "\"email\" ~ '.+@.+'"


def test_q1_cast_and_qualified_field_traversal_render(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = Float(id)") == ['CAST("id" AS double precision)']


def test_text_cast_and_scalar_function_sql_shapes(tmp_path: Path) -> None:
    assert _selected(
        tmp_path,
        "a = round(amount, 2)",
        "b = round(ratio)",
        'c = date_trunc("month", opened_on)',
        'd = date_trunc("minute", opened_at)',
        "e = Text(id)",
    ) == [
        'round("amount", 2)',
        'CASE WHEN abs(("ratio" - trunc("ratio"))) >= 0.5 THEN trunc("ratio") '
        '+ CASE WHEN "ratio" < 0 THEN -1.0 ELSE 1.0 END ELSE trunc("ratio") END',
        "CAST(date_trunc('month', CAST(\"opened_on\" AS timestamp)) AS date)",
        "date_trunc('minute', \"opened_at\")",
        'CAST("id" AS text)',
    ]


@pytest.mark.parametrize(
    ("operator", "expected"),
    [
        ("==", '"count" = 1'),
        ("!=", '"count" <> 1'),
        ("<", '"count" < 1'),
        ("<=", '"count" <= 1'),
        (">", '"count" > 1'),
        (">=", '"count" >= 1'),
    ],
)
def test_comparison_ir_maps_supported_operators(
    tmp_path: Path, operator: str, expected: str
) -> None:
    assert _selected(tmp_path, f"a = count {operator} 1") == [expected]


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("deleted_at is None", '"deleted_at" IS NULL'),
        ("deleted_at is not None", '"deleted_at" IS NOT NULL'),
    ],
)
def test_is_null_ir_renders_both_forms(
    tmp_path: Path, condition: str, expected: str
) -> None:
    assert _where(tmp_path, condition) == expected


def test_between_ir_renders_inclusive_predicate(tmp_path: Path) -> None:
    assert _where(tmp_path, "18 <= age <= 65") == '"age" BETWEEN 18 AND 65'


@pytest.mark.parametrize(
    ("operator", "expected"), [("+", '+"count"'), ("-", '-"count"')]
)
def test_unary_ir_renders_supported_operators(
    tmp_path: Path, operator: str, expected: str
) -> None:
    assert _selected(tmp_path, f"a = {operator}count") == [expected]


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("count + 2", '"count" + 2'),
        ("count - 2", '"count" - 2'),
        ("count * 2", '"count" * 2'),
        ("Float(count) / 2.0", '(CAST("count" AS double precision)) / 2.0'),
        ("count % 2", '"count" % 2'),
        ("active and done", '"active" AND "done"'),
        ("active or done", '"active" OR "done"'),
    ],
)
def test_binary_ir_renders_supported_operators(
    tmp_path: Path, expression: str, expected: str
) -> None:
    assert _selected(tmp_path, f"a = {expression}") == [expected]


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.


SPAN = SourceSpan(
    path="expressions.pietto",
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


def _typed_field(name: str, value_type: TypeRefIR) -> FieldRefIR:
    return FieldRefIR(
        span=SPAN,
        value_type=value_type,
        name=name,
        qualifier=(),
        field=None,
    )


def _unary(operator: str, operand: ExpressionIR) -> UnaryIR:
    return UnaryIR(
        span=SPAN, value_type=UNKNOWN_TYPE, operator=operator, operand=operand
    )


def _call(callee: str, *arguments: ExpressionIR) -> CallIR:
    return CallIR(
        span=SPAN,
        value_type=UNKNOWN_TYPE,
        callee=callee,
        callee_symbol=SymbolId(SymbolNamespace.CALLABLE, callee),
        arguments=arguments,
    )


def test_same_value_is_parenthesised_is_not_distinct_from() -> None:
    assert (
        render_expression_sql(_call("same_value", _field("code"), _literal("x")))
        == "(\"code\" IS NOT DISTINCT FROM 'x')"
    )
    with pytest.raises(ValueError, match="same_value expects 2"):
        render_expression_sql(_call("same_value", _field("code")))


def test_now_is_the_statement_start_in_utc_whatever_the_session_time_zone() -> None:
    # statement_timestamp() is one value per statement; AT TIME ZONE 'UTC'
    # gives its UTC civil timestamp without a time zone in every session.
    assert (
        render_expression_sql(_call("now"))
        == "(statement_timestamp() AT TIME ZONE 'UTC')"
    )
    with pytest.raises(ValueError, match="now expects 0"):
        render_expression_sql(_call("now", _literal(1)))


def test_int_arithmetic_of_32_bit_literals_is_computed_in_bigint() -> None:
    def literal(value: int) -> LiteralIR:
        return LiteralIR(span=SPAN, value_type=INT_TYPE, value=value)

    def binary(left: ExpressionIR, operator: str, right: ExpressionIR) -> BinaryIR:
        return BinaryIR(
            span=SPAN, value_type=INT_TYPE, left=left, operator=operator, right=right
        )

    def negative(value: int) -> UnaryIR:
        return UnaryIR(
            span=SPAN, value_type=INT_TYPE, operator="-", operand=literal(value)
        )

    field = _typed_field("n", INT_TYPE)
    none = LiteralIR(span=SPAN, value_type=INT_TYPE, value=None)
    cases = [
        (binary(literal(65536), "*", literal(65536)), "CAST(65536 AS bigint) * 65536"),
        (
            binary(negative(2147483647), "-", literal(1)),
            "CAST(-2147483647 AS bigint) - 1",
        ),
        (binary(literal(9), "%", literal(4)), "CAST(9 AS bigint) % 4"),
        (
            binary(binary(literal(7), "/", literal(2)), "+", literal(1)),
            "CAST(7 / 2 AS bigint) + 1",
        ),
        (
            binary(
                ConditionalIR(
                    span=SPAN,
                    value_type=INT_TYPE,
                    condition=_literal(True),
                    when_true=literal(5),
                    when_false=none,
                ),
                "*",
                literal(1000000000),
            ),
            "CAST(CASE WHEN TRUE THEN 5 ELSE NULL END AS bigint) * 1000000000",
        ),
        (
            binary(
                replace(_call("abs", negative(5)), value_type=INT_TYPE),
                "*",
                literal(1000000000),
            ),
            "CAST(abs((-5)) AS bigint) * 1000000000",
        ),
        (
            binary(
                replace(_call("coalesce", none, literal(5)), value_type=INT_TYPE),
                "-",
                replace(_call("nullif", literal(5), literal(0)), value_type=INT_TYPE),
            ),
            "CAST(COALESCE(NULL, 5) AS bigint) - NULLIF(5, 0)",
        ),
        (
            binary(
                replace(_call("nullif", field, literal(5)), value_type=INT_TYPE),
                "*",
                literal(2),
            ),
            'NULLIF("n", 5) * 2',
        ),
        (
            binary(
                replace(_call("nullif", literal(5), field), value_type=INT_TYPE),
                "*",
                literal(2),
            ),
            'CAST(NULLIF(5, "n") AS bigint) * 2',
        ),
        (binary(literal(7), "/", literal(2)), "7 / 2"),
        (binary(field, "*", literal(2)), '"n" * 2'),
        (binary(literal(2), "*", field), '2 * "n"'),
        (binary(literal(1 << 31), "*", literal(2)), "2147483648 * 2"),
        # PostgreSQL reads `-2147483648` as integer's minimum.
        (
            binary(negative(1 << 31), "*", literal(2)),
            "CAST(-2147483648 AS bigint) * 2",
        ),
        (
            UnaryIR(
                span=SPAN,
                value_type=INT_TYPE,
                operator="-",
                operand=negative(1 << 31),
            ),
            "-CAST(-2147483648 AS bigint)",
        ),
        (negative((1 << 31) - 1), "-2147483647"),
    ]
    for expression, expected in cases:
        assert render_expression_sql(expression) == expected


@pytest.mark.parametrize("position", (1, 2))
def test_substr_refuses_static_indexes_outside_postgres_int32(position: int) -> None:
    arguments: list[ExpressionIR] = [_field("name"), _literal(1), _literal(1)]
    arguments[position] = _literal(1 << 31)

    with pytest.raises(ValueError, match="substring index"):
        render_expression_sql(_call("substr", *arguments))


@pytest.mark.parametrize(
    "callee_symbol",
    [None, SymbolId(SymbolNamespace.CALLABLE, "upper")],
)
def test_postgres_call_requires_exact_callable_identity(
    callee_symbol: SymbolId | None,
) -> None:
    expression = CallIR(
        span=SPAN,
        value_type=UNKNOWN_TYPE,
        callee="lower",
        callee_symbol=callee_symbol,
        arguments=(_literal("x"),),
    )

    with pytest.raises(ValueError, match="function identity"):
        render_expression_sql(expression)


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

    assert render_expression_sql(expression) == expected
    with pytest.raises(ValueError):
        render_expression_sql(
            MembershipIR(
                span=SPAN,
                value_type=UNKNOWN_TYPE,
                value=_call("unknown", _literal(1)),
                options=(),
                negated=negated,
            )
        )


@pytest.mark.parametrize(
    "expression",
    [
        CallIR(
            span=SPAN,
            value_type=_builtin_type("Float", NullabilityIR.NON_NULL),
            callee="round",
            callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "round"),
            arguments=(
                _typed_field("ratio", _builtin_type("Float", NullabilityIR.NON_NULL)),
                LiteralIR(span=SPAN, value_type=INT_TYPE, value=1),
            ),
        ),
        CallIR(
            span=SPAN,
            value_type=_builtin_type("Date", NullabilityIR.NON_NULL),
            callee="date_trunc",
            callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "date_trunc"),
            arguments=(
                LiteralIR(
                    span=SPAN,
                    value_type=_builtin_type("Text", NullabilityIR.NON_NULL),
                    value="hour",
                ),
                _typed_field(
                    "opened_on", _builtin_type("Date", NullabilityIR.NON_NULL)
                ),
            ),
        ),
        CallIR(
            span=SPAN,
            value_type=_builtin_type("Date", NullabilityIR.NON_NULL),
            callee="date_trunc",
            callee_symbol=SymbolId(SymbolNamespace.CALLABLE, "date_trunc"),
            arguments=(
                LiteralIR(span=SPAN, value_type=INT_TYPE, value="year"),
                _typed_field(
                    "opened_on", _builtin_type("Date", NullabilityIR.NON_NULL)
                ),
            ),
        ),
    ],
)
def test_scalar_renderer_refuses_unapproved_typed_shapes(
    expression: ExpressionIR,
) -> None:
    with pytest.raises(ValueError):
        render_expression_sql(expression)


def test_division_renders_sql_division_without_a_cast() -> None:
    left = FieldRefIR(
        span=SPAN, value_type=INT_TYPE, name="n", qualifier=(), field=None
    )
    right = LiteralIR(span=SPAN, value_type=INT_TYPE, value=2)
    integer = BinaryIR(
        span=SPAN, value_type=INT_TYPE, left=left, operator="/", right=right
    )

    assert render_expression_sql(integer) == '"n" / 2'
    for other in (
        replace(
            integer, value_type=FLOAT_TYPE, left=replace(left, value_type=FLOAT_TYPE)
        ),
        replace(integer, value_type=UNKNOWN_TYPE),
        replace(integer, left=_field("n")),
    ):
        assert render_expression_sql(other) == '"n" / 2'


def test_float_remainder_never_reaches_the_single_file_postgres_renderer() -> None:
    expression = BinaryIR(
        span=SPAN,
        value_type=FLOAT_TYPE,
        left=_typed_field("ratio", FLOAT_TYPE),
        operator="%",
        right=LiteralIR(span=SPAN, value_type=FLOAT_TYPE, value=0.1),
    )

    with pytest.raises(ValueError, match="Float remainder requires project emission"):
        render_expression_sql(expression)


@pytest.mark.parametrize(
    "expression",
    [
        _call("unknown", _literal(1)),
        _call("lower", _literal("a"), _literal("b")),
        BinaryIR(
            span=SPAN,
            value_type=UNKNOWN_TYPE,
            left=_literal(1),
            operator="^",
            right=_literal(2),
        ),
        ExpressionIR(span=SPAN, value_type=UNKNOWN_TYPE),
    ],
)
def test_unsupported_calls_kinds_and_operators_are_not_silently_rendered(
    expression: ExpressionIR,
) -> None:
    with pytest.raises(ValueError):
        render_expression_sql(expression)


def test_concat_uses_the_null_propagating_postgres_operator_forge() -> None:
    # PostgreSQL concat() skips NULL arguments; Pietto concat is NULL then.
    text = _builtin_type("Text", NullabilityIR.NULLABLE)

    def typed(value: StaticValue) -> LiteralIR:
        return LiteralIR(span=SPAN, value_type=text, value=value)

    code = _typed_field("code", text)
    assert render_expression_sql(_call("concat", code, typed("-"))) == (
        "(\"code\" || '-')"
    )
    lowered = replace(_call("lower", code), value_type=text)
    assert render_expression_sql(
        _call("concat", typed("雪"), lowered, typed(None))
    ) == ("('雪' || lower(\"code\") || NULL)")
    # `||` of a jsonb, an array or a bytea is no text: an operand not known
    # to be Text is cast.
    assert render_expression_sql(
        _call("concat", _field("payload"), _literal(None))
    ) == ('(CAST("payload" AS text) || CAST(NULL AS text))')
    with pytest.raises(ValueError, match="concat expects at least 2"):
        render_expression_sql(_call("concat", code))


def test_lpad_never_truncates_and_add_months_clamps_forge() -> None:
    # PostgreSQL lpad() truncates a longer text; Pietto's lpad keeps it.
    code, width = _field("code"), _field("width")
    assert render_expression_sql(_call("lpad", code, width, _literal("0"))) == (
        'CASE WHEN length("code") >= "width" THEN "code" '
        'ELSE lpad("code", CAST("width" AS integer), \'0\') END'
    )
    # A date plus months is a timestamp, clamped to the end of a shorter month.
    assert render_expression_sql(_call("add_months", _field("due"), _literal(1))) == (
        'CAST(("due" + make_interval(months => CAST(1 AS integer))) AS date)'
    )
    assert render_expression_sql(_call("add_months", _literal(None), _literal(1))) == (
        "CAST((CAST(NULL AS date) + make_interval(months => CAST(1 AS integer))) "
        "AS date)"
    )
    for fill in ("00", "", None):
        with pytest.raises(ValueError, match="one-character Text literal fill"):
            render_expression_sql(_call("lpad", code, width, _literal(fill)))
    # PostgreSQL folds a literal width's cast when it plans the statement, so
    # one outside int4 fails even where Python keeps the text.
    for literal in (_literal(1 << 31), _unary("-", _literal((1 << 31) + 1))):
        with pytest.raises(ValueError, match="lpad width is outside signed int32"):
            render_expression_sql(_call("lpad", code, literal, _literal("0")))
    assert "CAST(CAST(-2147483648 AS bigint) AS integer)" in render_expression_sql(
        _call("lpad", code, _unary("-", _literal(1 << 31)), _literal("0"))
    )
