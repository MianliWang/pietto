from __future__ import annotations

import pytest

from _pietto_semantic_public import check, sql


def test_valid_decimal_precision_scale_type_arguments_remain_plain_decimal() -> None:
    diagnostics = check(
        "type Money = Decimal(12, 2)\n"
        "constraint valid(amount: Decimal(38, 38)) -> Bool:\n"
        "    return True\n"
        "derive keep(amount: Decimal(1, 0) | None) -> Decimal(10, 2) | None:\n"
        "    return amount\n"
        "shape Product:\n"
        "    price: Decimal(12, 2)\n"
        "    money: Money\n"
        "    plain: Decimal\n"
        "    empty: Decimal()\n"
        "    label: Text(max = 255)\n"
    )

    # Each argument form reads as the plain logical Decimal.
    assert diagnostics == ()


@pytest.mark.parametrize(
    ("type_expr", "message"),
    [
        (
            "Decimal(10)",
            "Decimal precision-scale requires exactly two positional integer literal arguments",
        ),
        (
            "Decimal(10, 2, 0)",
            "Decimal precision-scale requires exactly two positional integer literal arguments",
        ),
        (
            "Decimal(precision = 10, scale = 2)",
            "Decimal precision-scale requires exactly two positional integer literal arguments",
        ),
        ("Decimal(10.5, 2)", "Decimal precision and scale must be integer literals"),
        ('Decimal("10", 2)', "Decimal precision and scale must be integer literals"),
        ("Decimal(True, 2)", "Decimal precision and scale must be integer literals"),
        ("Decimal(None, 2)", "Decimal precision and scale must be integer literals"),
        ("Decimal(max, 2)", "Decimal precision and scale must be integer literals"),
        (
            "Decimal(schema.max, 2)",
            "Decimal precision and scale must be integer literals",
        ),
        ("Decimal(max(10), 2)", "Decimal precision and scale must be integer literals"),
        ("Decimal(10 + 1, 2)", "Decimal precision and scale must be integer literals"),
        ("Decimal(-10, 2)", "Decimal precision and scale must be integer literals"),
        ("Decimal(+10, 2)", "Decimal precision and scale must be integer literals"),
        (
            "Decimal(0, 0)",
            "Decimal precision must be an integer from 1 to 65",
        ),
        (
            "Decimal(66, 0)",
            "Decimal precision must be an integer from 1 to 65",
        ),
        (
            "Decimal(10, 11)",
            "Decimal scale must be an integer from 0 to precision",
        ),
    ],
)
def test_invalid_decimal_precision_scale_type_arguments_fail_closed(
    type_expr: str,
    message: str,
) -> None:
    diagnostics = check(f"shape Product:\n    price: {type_expr}\n")

    assert _error_diagnostics(diagnostics) == [("PIE-S2004", "error", message)]


def test_invalid_decimal_argument_diagnostic_uses_type_expression_span() -> None:
    diagnostic = check("shape Product:\n    price: Decimal(0, 0)\n")[0]

    assert diagnostic.code == "PIE-S2004"
    location = diagnostic.location
    assert location is not None
    assert location.end_column is not None
    assert location.line == 2
    assert location.column == 12
    assert location.end_line == 2
    assert location.end_column > location.column


def test_empty_decimal_arguments_preserve_plain_decimal_compatibility() -> None:
    assert check("shape Product:\n    amount: Decimal()\n") == ()


def test_non_decimal_type_arguments_remain_compatibility_surface() -> None:
    assert (
        check(
            "type Label = Text(max = 32, encoding = utf8)\n"
            "shape Product:\n"
            "    count: Int(max = 5000)\n"
            "    label: Label\n"
        )
        == ()
    )


def test_decimal_precision_scale_validation_adds_no_sql_output() -> None:
    source = (
        "shape Product:\n"
        "    price: Decimal(12, 2)\n"
        'source products: Product = postgres.table("products")\n'
        "table projected:\n"
        "    from products\n"
        "    select:\n"
        "        price\n"
    )
    assert check(source) == ()
    combined_sql = "\n".join(sql(source).values())

    assert "DECIMAL(" not in combined_sql
    assert "NUMERIC(" not in combined_sql
    assert "precision" not in combined_sql
    assert "scale" not in combined_sql


def _error_diagnostics(
    diagnostics: tuple,
) -> list[tuple[str, str, str]]:
    return [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in diagnostics
        if diagnostic.severity == "error"
    ]


@pytest.mark.parametrize("precision,scale", ((39, 4), (65, 30), (65, 31), (65, 65)))
def test_extended_parameter_domain_keeps_scale_independent_of_producer(
    precision, scale
):
    assert check(f"shape Product:\n    price: Decimal({precision}, {scale})\n") == ()
