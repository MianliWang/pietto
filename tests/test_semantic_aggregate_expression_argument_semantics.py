from __future__ import annotations

import json
from pathlib import Path
from typing import cast

import pytest

import pietto.cli as cli

from _pietto_semantic_public import Checked, check, checked, output_types, relation, run
from _pietto_semantic_expressions import run_json
from _pietto_semantic_messages import aggregate_argument, staging

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float | None\n"
    "    price: Decimal\n"
    "    discount: Decimal\n"
    "    active: Bool\n"
    'source orders: Order = postgres.table("orders")\n'
)

DECIMAL_AMOUNT_PREFIX = (
    "shape Order:\n"
    "    amount: Decimal\n"
    "    score: Float\n"
    "    customer_id: UUID\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    (
        "projection",
        "expected_argument_type",
        "expected_argument_nullability",
        "expected_result_type",
    ),
    [
        ("value = sum(amount + tax)", "Int", "non_null", "Int"),
        ("value = min(amount + tax)", "Int", "non_null", "Int"),
        ("value = max(score * weight)", "Float", "nullable", "Float"),
        ("value = max(-amount)", "Int", "non_null", "Int"),
        ("value = min(price + discount)", "Decimal", "non_null", "Decimal"),
        ("value = max(price + amount)", "Decimal", "non_null", "Decimal"),
        ("value = sum(+amount)", "Int", "non_null", "Int"),
        ("value = sum(-amount)", "Int", "non_null", "Int"),
        ("value = sum(amount * tax)", "Int", "non_null", "Int"),
        ("value = avg(score * score)", "Float", "non_null", "Float"),
        ("value = avg(score + weight)", "Float", "nullable", "Float"),
        ("value = avg(score * weight)", "Float", "nullable", "Float"),
        (
            "value = sum(price + price)",
            "Decimal",
            "non_null",
            "Decimal",
        ),
        (
            "value = sum(price + discount)",
            "Decimal",
            "non_null",
            "Decimal",
        ),
        (
            "value = sum(price + amount)",
            "Decimal",
            "non_null",
            "Decimal",
        ),
        (
            "value = avg(price - discount)",
            "Decimal",
            "non_null",
            "Decimal",
        ),
        (
            "value = sum(price * discount)",
            "Decimal",
            "non_null",
            "Decimal",
        ),
        (
            "value = avg(price * price)",
            "Decimal",
            "non_null",
            "Decimal",
        ),
    ],
)
def test_field_arithmetic_in_numeric_aggregates(
    projection: str,
    expected_argument_type: str,
    expected_argument_nullability: str,
    expected_result_type: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )
    (aggregate,) = relation(result.source)["aggregates"]
    (argument,) = aggregate["arguments"]

    assert _errors(result) == []
    nullability = "non_null" if projection.startswith("value = sum") else "nullable"
    _assert_field(_schema(result)["value"], expected_result_type, nullability)
    _assert_field(_type(aggregate["result_type"]), expected_result_type, nullability)
    _assert_field(
        _type(argument["type"]), expected_argument_type, expected_argument_nullability
    )


def test_grouped_sum_avg_expression_arguments_are_semantically_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(amount + tax)\n"
        "        average = avg(score * weight)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    assert list(schema) == ["status", "total", "average"]
    _assert_field(schema["status"], "Text", "non_null")
    _assert_field(schema["total"], "Int", "non_null")
    _assert_field(schema["average"], "Float", "nullable")


def test_qualified_field_leaves_are_semantically_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(orders.amount + orders.tax)\n"
        "        average = avg(+orders.score)\n"
    )
    schema = _schema(result)

    assert _errors(result) == []
    _assert_field(schema["total"], "Int", "non_null")
    _assert_field(schema["average"], "Float", "nullable")


@pytest.mark.parametrize(
    ("projection", "function_name", "way"),
    [
        # Fields alone cannot write an argument without a field, a `/` or a `%`:
        # it is staged; one without a type gets its cause and no way.
        ("value = sum(1 + 2)", "sum", staging("sum")),
        ("value = avg(1)", "avg", staging("avg")),
        ("value = sum(amount / tax)", "sum", staging("sum")),
        ("value = sum(amount % tax)", "sum", staging("sum")),
        (
            "value = sum(price + score)",
            "sum",
            "a Decimal does not mix with a Float in `+`, `-` or `*`, here Decimal and "
            "Float; write `Float(price) + score`",
        ),
        ("value = count(1)", "count", None),
        ("value = count_distinct(len(status))", "count_distinct", None),
        ("value = min(1 + 2)", "min", None),
        ("value = max(amount % tax)", "max", None),
        ("value = min(amount % tax)", "min", None),
        ("value = max(abs(score))", "max", None),
    ],
)
def test_unsupported_aggregate_expression_arguments_use_s2315(
    projection: str,
    function_name: str,
    way: str | None,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [("PIE-S2315", aggregate_argument(function_name, way))]


@pytest.mark.parametrize(
    ("projection", "function_name", "actual_type"),
    [
        ("value = sum(lower(status))", "sum", "Text"),
        (
            "value = avg(active)",
            "avg",
            "Bool; write `avg(1 if active else 0)`, where None counts as False",
        ),
    ],
)
def test_known_nonnumeric_sum_avg_arguments_use_s2314(
    projection: str,
    function_name: str,
    actual_type: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2314",
            f"Aggregate function {function_name} expects Int, Float, Decimal, "
            f"or Duration field argument, got {actual_type}",
        )
    ]


def test_unknown_field_leaf_suppresses_aggregate_cascade() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = sum(missing + amount)\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: missing")]


_SHAPELESS_PREFIX = (
    'source items = postgres.table("shop.items")\nquery q:\n    from items\n'
)
_COUNT_ARGUMENT_ERROR = (
    "PIE-S2315",
    aggregate_argument("count"),
)


def test_counts_over_a_source_without_a_shape_keep_unknown_output_schemas() -> None:
    result = checked(
        'source items = postgres.table("shop.items")\n'
        "query total:\n    from items\n    select:\n        n = count()\n"
        "query per_kind:\n    from items\n    group by kind\n"
        "    select:\n        kind\n        n = count()\n"
        "query mixed:\n    from items\n    select:\n        n = count()\n"
        "        c = count(x)\n        d = count_distinct(lower(t))\n"
        "        s = sum(x * 2)\n        m = min(x)\n"
        "query grouped_mixed:\n    from items\n    group by kind\n"
        "    select:\n        kind\n        n = count()\n        c = count(x)\n"
    )
    code, document = run("explain", result.source)

    # Each output schema is unknown: explain lists no field of any of them.
    assert _errors(result) == []
    assert code == 0
    assert [
        (item["name"], item["output_schema"]["fields"])
        for item in document["metadata"]["relations"]
    ] == [("total", []), ("per_kind", []), ("mixed", []), ("grouped_mixed", [])]


@pytest.mark.parametrize("grouped", [False, True])
def test_unread_let_keeps_independent_aggregate_type_errors(grouped: bool) -> None:
    result = checked(
        _SHAPELESS_PREFIX
        + "    let k = x + 1\n"
        + ("    group by kind\n" if grouped else "")
        + "    select:\n"
        + ("        kind\n" if grouped else "")
        + '        a = min("a" == k)\n'
        + "        b = max(k == k)\n"
        + "        c = min(k)\n"
        + "        d = max(len(k))\n"
    )
    line = 8 if grouped else 6
    # Inside an expression argument `k` is read as its value (PL.48 (1)), as
    # `x + 1` written in place is: before, each read was PIE-S2102 too.
    assert [
        (d.code, d.message, d.located.line, d.located.column)
        for d in result.diagnostics
        if d.severity == "error"
    ] == [
        (
            "PIE-S2314",
            "Aggregate function min expects Int, Float, Decimal, Date, Timestamp, "
            "Duration, or Instant field argument, got Bool",
            line,
            13,
        ),
        (
            "PIE-S2314",
            "Aggregate function max expects Int, Float, Decimal, Date, Timestamp, "
            "Duration, or Instant field argument, got Bool",
            line + 1,
            13,
        ),
        ("PIE-S2102", "Unknown field: k", line + 2, 17),
        (
            "PIE-S2315",
            "Aggregate function max requires a direct field argument; "
            "expression arguments are not supported yet",
            line + 3,
            13,
        ),
    ]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    select:\n        m = min(x + 1)\n",
            (
                "PIE-S2315",
                "Aggregate function min requires a direct field argument; "
                "expression arguments are not supported yet",
                5,
                13,
            ),
        ),
        (
            "    let y = x\n    select:\n        a = max(y)\n",
            ("PIE-S2102", "Unknown field: y", 6, 17),
        ),
        (
            "    select:\n        kind\n        m = max(x)\n",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
                6,
                13,
            ),
        ),
        # Before: a `string_agg` of such fields passed check beside another
        # projection, and failed to emit (PIE-I1000 beside a window).
        (
            '    select:\n        kind\n        s = string_agg(t, ",", order by x)\n',
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
                6,
                13,
            ),
        ),
        (
            '    select:\n        s = string_agg(t, ",", order by x)\n'
            "        w = rank() window(order by x)\n",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
                5,
                13,
            ),
        ),
        (
            "    select:\n        c = count(x, y)\n",
            (
                "PIE-S2309",
                "Aggregate function count expects 0 or 1 arguments, got 2",
                5,
                13,
            ),
        ),
        (
            "    let y = x\n    select:\n        m = min(y, 1, 2)\n",
            (
                "PIE-S2309",
                "Aggregate function min expects 1 arguments, got 3; for more "
                "values, nest two-argument calls: min(a, min(b, c))",
                6,
                13,
            ),
        ),
        (
            "    group by kind\n    select:\n        kind\n"
            "        d = count_distinct()\n",
            (
                "PIE-S2309",
                "Aggregate function count_distinct expects at least 1 argument, got 0",
                7,
                13,
            ),
        ),
        # An argument with an error of its own has no PIE-S2309 beside it.
        (
            "    select:\n        c = count(other.x, y)\n",
            ("PIE-S2102", "Unknown field: other.x", 5, 19),
        ),
        # A part of known type is checked as over a known row: no field type
        # makes these arguments typed, so they are PIE-S2315 as over any.
        (
            '    select:\n        c = count(x + "a")\n',
            _COUNT_ARGUMENT_ERROR + (5, 13),
        ),
        (
            "    group by kind\n    select:\n        kind\n"
            "        c = count(t + True)\n",
            _COUNT_ARGUMENT_ERROR + (7, 13),
        ),
        (
            '    let y = x - "a"\n    select:\n        c = count(y)\n',
            _COUNT_ARGUMENT_ERROR + (6, 13),
        ),
        (
            "    select:\n        c = count(lower(x + 1))\n",
            _COUNT_ARGUMENT_ERROR + (5, 13),
        ),
        # `concat` of any arity gives a Text, which `sum` does not take.
        (
            "    group by kind\n    select:\n        kind\n"
            "        s = sum(concat(t, u, t))\n",
            (
                "PIE-S2314",
                "Aggregate function sum expects Int, Float, Decimal, or Duration field "
                "argument, got Text",
                7,
                13,
            ),
        ),
        (
            "    select:\n        c = count((x + 1) and y)\n",
            _COUNT_ARGUMENT_ERROR + (5, 13),
        ),
        # A field has one type in all its reads, also through `let:` values
        # and a qualified name: none is both the `Text` that `len` takes and
        # a number.
        (
            "    select:\n        c = count(len(x) + x)\n",
            _COUNT_ARGUMENT_ERROR + (5, 13),
        ),
        (
            "    select:\n        c = count((x + 1) % len(items.x))\n",
            _COUNT_ARGUMENT_ERROR + (5, 13),
        ),
        (
            "    group by kind\n    select:\n        kind\n"
            "        c = count(len(t) + t)\n",
            _COUNT_ARGUMENT_ERROR + (7, 13),
        ),
        (
            "    let y = len(x) + x\n    select:\n        c = count(y)\n",
            _COUNT_ARGUMENT_ERROR + (6, 13),
        ),
        (
            "    let z = x\n    let y = len(z) * z\n"
            "    select:\n        c = count(y)\n",
            _COUNT_ARGUMENT_ERROR + (7, 13),
        ),
    ],
)
def test_aggregate_over_a_source_without_a_shape_checks_its_argument_form(
    body: str,
    expected: tuple[str, str, int, int],
) -> None:
    result = checked(_SHAPELESS_PREFIX + body)

    # Before: each passed check and failed to emit with PIE-B1000; now each is
    # refused as over a known row whose field types the argument's form allows.
    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.located.line,
            diagnostic.located.column,
        )
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [expected]


@pytest.mark.parametrize(
    ("lets", "read", "written"),
    [
        ("let d = amount * 2", "sum(d + 1)", "sum(amount * 2 + 1)"),
        (
            "let d = amount\n    let e = d - tax",
            "avg(e * 2)",
            "avg((amount - tax) * 2)",
        ),
        ("let d = amount", "count(d + tax)", "count(amount + tax)"),
        (
            "let l = lower(status)",
            "count_distinct(trim(l))",
            "count_distinct(trim(lower(status)))",
        ),
        (
            "let l = status",
            'string_agg(l if active else "-", ",", order by amount)',
            'string_agg(status if active else "-", ",", order by amount)',
        ),
        ("let f = score", "sum(f * 2.0)", "sum(score * 2.0)"),
        # The other aggregates, and refused forms, report what the field does.
        ("let d = amount % 2", "sum(d + 1)", "sum(amount % 2 + 1)"),
        ("let d = amount", "sum(d if active else 0)", "sum(amount if active else 0)"),
        ("let d = price", "avg(d + 1)", "avg(price + 1)"),
        ("let l = status", "count_distinct(len(l))", "count_distinct(len(status))"),
        (
            "let d = amount",
            "first(d + 1, order by tax)",
            "first(amount + 1, order by tax)",
        ),
        ("let d = amount", "min(d + 1)", "min(amount + 1)"),
        ("let d = score", "median(d * 2.0)", "median(score * 2.0)"),
        ("let d = amount", "max(abs(d))", "max(abs(amount))"),
        ("let d = amount", "sum(d + nosuch)", "sum(amount + nosuch)"),
        # A `let` name passed to a def is null where its value is, and only
        # there: of a field or a computed value it has the value's type.
        ("let n = None", "sum(nn(n) + 1)", "sum(nn(None) + 1)"),
        ("let n = amount", "sum(nn(n) + 1)", "sum(nn(amount) + 1)"),
        ("let n = amount * 2", "sum(nn(n) + 1)", "sum(nn(amount * 2) + 1)"),
        # Below a conditional, a membership test and a cast as well.
        (
            "let d = amount",
            "count(d if active else d)",
            "count(amount if active else amount)",
        ),
        ("let d = amount", "count(d in (d, 2))", "count(amount in (amount, 2))"),
        ("let d = amount", "sum(Float(d))", "sum(Float(amount))"),
    ],
)
@pytest.mark.parametrize("shaped", [True, False])
def test_a_let_name_inside_an_aggregate_argument_is_read_as_its_value(
    lets: str, read: str, written: str, shaped: bool
) -> None:
    """PL.48 (1): an aggregate reads a `let:` name inside its expression
    argument as its value, so `sum`, `avg`, `count`, `count_distinct` and
    `string_agg` accept what they accept with the value written in place and
    every aggregate reports what it reports for that value, also over a row
    of unknown type, and a name passed to a def is null where its value is
    (before: PIE-S2102 `Unknown field`, or over a known row PIE-S2315 for
    `min`, `max` and the Float statistics whatever the value)."""

    def errors(body: str) -> list[tuple[str, str]]:
        source = "def nn(x: Int) -> Int: return x\n" + (
            SOURCE_PREFIX + "query q:\n    from orders\n"
            if shaped
            else _SHAPELESS_PREFIX
        )
        result = checked(source + f"    {lets}\n    select:\n        v = {body}\n")
        return [
            (diagnostic.code, diagnostic.message)
            for diagnostic in result.diagnostics
            if diagnostic.severity == "error"
        ]

    assert errors(read) == errors(written)


# A value of only `None` has no type and no error of its own, so an extra one
# makes a wrong number of arguments, as an extra typed one does.
@pytest.mark.parametrize(
    ("body", "expected"),
    [
        ("    select:\n        c = count(amount, None)\n", ("count", "0 or 1", 2, 14)),
        (
            "    group by status\n    select:\n        status\n"
            "        s = sum(amount, None)\n",
            (
                "sum",
                "1",
                "2",
                16,
            ),
        ),
        (
            "    let nothing = None\n    select:\n        a = avg(amount, nothing)\n",
            ("avg", "1", 2, 15),
        ),
    ],
)
def test_an_extra_none_argument_is_a_wrong_aggregate_arity(
    body: str, expected: tuple[str, str, int | str, int]
) -> None:
    name, arity, count, line = expected
    diagnostics = check(
        SOURCE_PREFIX + "query q:\n    from orders\n" + body, "--check-mode", "strict"
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.located.line,
            diagnostic.located.column,
        )
        for diagnostic in diagnostics
    ] == [
        (
            "PIE-S2309",
            f"Aggregate function {name} expects {arity} arguments, got {count}",
            line,
            13,
        )
    ]


@pytest.mark.parametrize(
    "argument",
    [
        "x + 1",
        "-x * 2.5",
        "x % 2",
        "x - y",
        "x and True",
        "len(t) + 1",
        "lower(t)",
        "x * x - items.x",
        "len(t) * len(t) + x",
        # A null has no type and takes the one its operator takes, as the
        # database types it from the other operand.
        "x + None",
    ],
)
def test_count_over_a_source_without_a_shape_takes_literals_its_operators_take(
    argument: str,
) -> None:
    result = checked(
        _SHAPELESS_PREFIX + f"    select:\n        n = count({argument})\n"
    )

    # Such a form passes as over a row of some field types; its output keeps no
    # type, as emission refuses it as before (PIE-B1000).
    assert _errors(result) == []
    assert relation(result.source)["output_schema"]["fields"] == []


def test_aggregate_over_a_source_without_a_shape_keeps_an_argument_error() -> None:
    result = checked(
        _SHAPELESS_PREFIX + "    select:\n        kind\n        c = count(x and 1)\n"
    )

    # The argument's own error explains it, as before: no PIE-S2315 beside it,
    # and no aggregate to mix with `kind` (PIE-S2312).
    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.located.line,
            diagnostic.located.column,
        )
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [
        (
            "PIE-S2105",
            "Invalid operands for operator and: expected Bool operands",
            6,
            19,
        )
    ]


def test_projection_alias_is_not_an_aggregate_argument_leaf() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        subtotal = amount + tax\n"
        "        value = sum(subtotal + tax)\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: subtotal")]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = sum(avg(amount))",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            "value = sum(amount) if any(o.amount > 0 for o in orders) else 1",
            (
                "PIE-S2310",
                "An output that computes over sum() cannot hold `any(...)` over a relation; select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
    ],
)
def test_nested_aggregate_and_composition_boundaries_remain_unchanged(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_having_takes_an_aggregate_of_an_expression() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(amount + tax)\n"
        "    having:\n"
        "        sum(amount + tax) > 1000\n"
    )

    assert _errors(result) == []


@pytest.mark.parametrize(
    ("dialect", "connector", "expected_sql"),
    [
        (
            "postgres",
            "postgres.table",
            'SELECT\n    COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total"\nFROM "orders"',
        ),
        (
            "mysql",
            "mysql.table",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    COALESCE(SUM((`amount` + `tax`)), 0) AS `total`\nFROM `orders`",
        ),
    ],
)
def test_emit_sql_for_aggregate_expression_argument_succeeds_after_sql_slice(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    dialect: str,
    connector: str,
    expected_sql: str,
) -> None:
    source = (
        SOURCE_PREFIX.replace("postgres.table", connector) + "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(amount + tax)\n"
    )
    semantic_result = checked(source)
    path = _write(tmp_path, f"aggregate-expression-{dialect}.pietto", source)
    output = tmp_path / f"{dialect}.sql"

    assert _errors(semantic_result) == []
    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                dialect,
                "--format=json",
                "--output",
                str(output),
            ]
        )
        == 0
    )
    captured = capsys.readouterr()
    result = cast(dict[str, object], json.loads(captured.out))
    artifacts = cast(list[dict[str, object]], result["artifacts"])

    assert captured.err == ""
    assert result["ok"] is True
    assert result["diagnostics"] == []
    assert result["output"] == {"path": str(output), "written": True}
    assert artifacts == [
        {
            "kind": "relation",
            "name": "aggregate_stats",
            "sql": expected_sql,
        }
    ]
    assert (
        output.read_text(encoding="utf-8") == f"-- aggregate_stats\n{expected_sql};\n"
    )


def _schema(result: Checked) -> dict[str, tuple[str | None, str]]:
    return output_types(result.source)


def _type(type_ref: dict) -> tuple[str | None, str]:
    return type_ref["canonical_name"], type_ref["nullability"]


def _errors(result: Checked) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _assert_field(
    field: tuple[str | None, str], expected_type: str, expected_nullability: str
) -> None:
    assert field == (expected_type, expected_nullability)


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path


@pytest.mark.parametrize(
    ("aggregate", "codes"),
    (
        ("count(a40)", ["PIE-S2315", "PIE-S2328"]),
        ('string_agg(a40, ",", order by id)', ["PIE-S2328"]),
    ),
)
def test_aggregate_let_argument_expands_each_shared_let_value_once(
    aggregate: str, codes: list[str]
) -> None:
    # Each let names the one before it twice: an expansion along every path
    # takes 2**40 steps (before: check never finished); one per let, some tens.
    lets = "    let a0 = cat\n" + "".join(
        f"    let a{i} = coalesce(a{i - 1}, a{i - 1})\n" for i in range(1, 41)
    )
    source = (
        "shape Row:\n    id: Int\n    cat: Text\n    price: Int\n"
        'source items: Row = postgres.table("items")\n'
        f"table q:\n    from items\n{lets}    group by price\n"
        f"    select:\n        price\n        s = {aggregate}\n"
    )
    result = checked(source)

    messages = {
        "PIE-S2315": aggregate_argument("count"),
        "PIE-S2328": "Expression exceeds the single-file let inline expansion limit "
        "of 100000 expression nodes after inlining the let bindings it reads "
        "(first at let binding a16)",
    }
    assert [
        (item.code, item.located.line, item.located.column, item.message)
        for item in result.diagnostics
    ] == [(code, 52, 13, messages[code]) for code in codes]


def test_aggregate_expression_arguments_remain_accepted() -> None:
    result = _analyze("total = sum(amount + amount)")

    assert [diagnostic.code for diagnostic in result.diagnostics] == []


def test_direct_field_aggregate_vocabulary_remains_accepted() -> None:
    result = _analyze("total = sum(amount)")

    assert [diagnostic.code for diagnostic in result.diagnostics] == []


def _analyze(projections: str):
    parsed = checked(
        DECIMAL_AMOUNT_PREFIX
        + "table totals:\n    from orders\n    select:\n        "
        + projections.replace("\n", "\n        ")
        + "\n"
    )
    return parsed


def test_unknown_row_float_remainder_leaves_a_possible_count_argument_type():
    result = checked(
        'source items = postgres.table("items")\nquery q:\n    from items\n    select c = count(x % 2.5)\n'
    )
    assert not [item for item in result.diagnostics if item.severity == "error"]


@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
@pytest.mark.parametrize(
    ("grouped", "order", "ends"),
    [
        (False, "placed", "end it with `id`"),
        (False, "placed, id", None),
        (False, "placed, region", "end it with `id`"),
        (False, "id + 1", None),
        (True, "9 - id desc", None),
        (False, "placed + 1", "end it with `id`"),
        # The rows of one group agree on `region`, so the key needs it no more.
        (True, "placed, id", None),
        (True, "note", None),
        (False, "note desc", None),
    ],
)
def test_string_agg_needs_an_order_whose_ties_change_no_text(
    grouped: bool, order: str, ends: str | None, mode: str
) -> None:
    document = run_json(
        "check",
        "shape Order:\n    id: Int\n    region: Text\n    placed: Int\n    note: Text\n"
        '    order_key = unique(id)\nsource orders: Order = postgres.table("orders")\n'
        "query result:\n    from orders\n"
        + ("    group by region\n" if grouped else "")
        + "    select:\n"
        f'        notes = string_agg(note, ",", order by {order})\n',
        "--check-mode",
        mode,
    )
    found = [
        (item["code"], item["severity"], item["location"]["line"], item["message"])
        for item in document["diagnostics"]
    ]
    shown = "its `order by`" if "+" in order else f"`order by {order}`"
    assert found == (
        []
        if ends is None
        else [
            (
                "PIE-S2104",
                "error",
                11,
                f"Rows that tie on {shown} can change the text that "
                "`string_agg` returns: the order ends in no unique key of its rows; "
                f"{ends}, or order by the value itself",
            )
        ]
    )
