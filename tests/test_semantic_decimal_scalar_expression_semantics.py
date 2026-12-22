from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_semantic_public import Checked, checked, output_types
from pietto import cli

SOURCE_PREFIX = (
    "shape Order:\n"
    "    price: Decimal\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    "expression_source",
    [
        "price + price",
        "price - price",
    ],
)
def test_decimal_add_subtract_computed_projection_schema_is_locked(
    expression_source: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {expression_source}\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source) == {"value": ("Decimal", "unknown")}


def test_decimal_arithmetic_inside_decimal_comparison_shape_is_locked() -> None:
    result = checked(
        SOURCE_PREFIX + "table filtered:\n"
        "    from orders\n"
        "    where price - price == price - price\n"
        "    select:\n"
        "        price\n"
    )

    # The where clause's Decimal arithmetic and Bool comparison are accepted.
    assert result.diagnostics == ()
    assert output_types(result.source) == {"price": ("Decimal", "non_null")}


_DECIMAL_FLOAT = (
    "a Decimal does not mix with a Float in `+`, `-` or `*`, here {} and {}"
)
_NO_DECIMAL_LITERAL = (
    "there is no Decimal literal: rewrite the algebra with Int numbers, such as "
    "`x * 10000 > y` for `x > y * 0.0001`"
)
_NO_FORM = (
    "no form mixes a Decimal with a Float today, and neither converts to the other"
)


@pytest.mark.parametrize(
    ("expression_source", "operator", "rule", "way"),
    [
        # Only a Float literal has the Int rewrite.
        ("score + price", "+", _DECIMAL_FLOAT.format("Float", "Decimal"), _NO_FORM),
        ("price + score", "+", _DECIMAL_FLOAT.format("Decimal", "Float"), _NO_FORM),
        (
            "price - 1.5",
            "-",
            _DECIMAL_FLOAT.format("Decimal", "Float"),
            _NO_DECIMAL_LITERAL,
        ),
        (
            "price * 2.00",
            "*",
            _DECIMAL_FLOAT.format("Decimal", "Float"),
            _NO_DECIMAL_LITERAL,
        ),
    ],
)
def test_invalid_decimal_arithmetic_forms_reuse_s2105(
    expression_source: str,
    operator: str,
    rule: str,
    way: str,
) -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = {expression_source}\n"
    )

    # A Decimal is a number: the message names its rule and the way, the suggestion.
    assert [(d.code, d.message, d.suggestion) for d in result.diagnostics] == [
        ("PIE-S2105", f"Invalid operands for operator {operator}: {rule}; {way}", way)
    ]


def test_decimal_sign_rewrite_named_by_s2105_is_accepted() -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        negated = 0 - price\n"
        "        plain = price\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source) == {
        "negated": ("Decimal", "unknown"),
        "plain": ("Decimal", "non_null"),
    }


def test_decimal_rule_reaches_json_suggestion_in_file_and_project(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tmp_path / "pietto.toml").write_text(
        'schema_version = 2\n[sources]\ninclude = ["*.pietto"]\n', encoding="utf-8"
    )
    (tmp_path / "main.pietto").write_text(
        "type Money = Decimal(12, 2)\n"
        "shape Order:\n    money: Money\n    score: Float\n"
        'source orders: Order = postgres.table("orders")\n'
        "table projected:\n    from orders\n    select:\n"
        "        doubled = money * 2\n        mixed = score - money\n"
        "        negated = -money\n        kept = +money\n",
        encoding="utf-8",
    )
    rules = [("-", 10, _DECIMAL_FLOAT.format("Float", "Decimal"))]

    for argv in (
        ["check", str(tmp_path / "main.pietto")],
        ["check", "--project", str(tmp_path)],
    ):
        assert cli.main([*argv, "--format", "json"]) == 1
        diagnostics = json.loads(capsys.readouterr().out)["diagnostics"]
        # The alias expands to Decimal, and the JSON suggestion carries the way.
        assert [
            (d["code"], d["location"]["line"], d["message"], d["suggestion"])
            for d in diagnostics
        ] == [
            (
                "PIE-S2105",
                line,
                f"Invalid operands for operator {op}: {rule}; {_NO_FORM}",
                _NO_FORM,
            )
            for op, line, rule in rules
        ]


def test_unknown_decimal_operand_suppresses_s2105_cascade() -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        value = missing + price\n"
    )

    assert _errors(result) == [("PIE-S2102", "Unknown field: missing")]
    assert "PIE-S2105" not in [diagnostic.code for diagnostic in result.diagnostics]


def test_decimal_division_remains_deferred_without_diagnostic() -> None:
    result = checked(
        SOURCE_PREFIX + "table projected:\n"
        "    from orders\n"
        "    select:\n"
        "        value = price / price\n"
    )

    assert result.diagnostics == ()
    assert output_types(result.source) == {"value": (None, "unknown")}


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "value = count_distinct(len(status))",
            (
                "PIE-S2315",
                "Aggregate function count_distinct requires a direct field "
                "argument; expression arguments are not supported yet",
            ),
        ),
        (
            "value = sum(avg(price))",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            "value = sum(price) if True else 1",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around sum(); select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
    ],
)
def test_aggregate_expression_boundaries_remain_deferred(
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


def test_direct_aggregate_inside_satisfying_still_uses_s2308() -> None:
    result = checked(
        SOURCE_PREFIX + "table aggregate_stats:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = sum(price)\n"
        "    having:\n"
        "        sum(price + price) > 1000\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2308",
            "Aggregate sum() is not allowed in having clause; use it only as a direct aliased select projection; `having` reads it by the name its select item gives it in a query with `group by`, such as `having total > 0` after `total = sum(x)`",
        )
    ]


def _errors(result: Checked) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]
