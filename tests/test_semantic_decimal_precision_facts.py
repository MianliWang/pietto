"""Decimal precision and scale are accepted, types stay logical, and no public output carries them."""

from __future__ import annotations

import json

import pytest

from _pietto_semantic_public import check, codes, output_types, run

BASE_SOURCE = (
    "type Money = Decimal(12, 2)\n"
    "shape Order:\n"
    "    price: Decimal(12, 2)\n"
    "    tax: Decimal(10, 4)\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    money: Money\n"
    "    status: Text\n"
    'source orders: Order = postgres.table("orders")\n'
)


def _table(relation: str, connector: str = "postgres.table") -> str:
    return BASE_SOURCE.replace("postgres.table", connector) + relation


def _select(*projections: str, name: str = "projected") -> str:
    return f"table {name}:\n    from orders\n    select:\n" + "".join(
        f"        {projection}\n" for projection in projections
    )


def _assert_public_documents_carry_no_precision_or_scale(
    source: str, dialect: str = "postgres"
) -> None:
    for command, flags in (
        ("check", ()),
        ("explain", ()),
        ("emit-sql", ("--dialect", dialect)),
    ):
        code, document = run(command, source, *flags)
        assert (code, document["diagnostics"]) == (0, [])
        text = json.dumps(document, ensure_ascii=True)
        for forbidden in ("DECIMAL(", "NUMERIC(", "precision", "scale"):
            assert forbidden not in text


def test_decimal_precision_and_scale_are_accepted_at_every_type_site() -> None:
    assert (
        check(
            "type Money = Decimal(12, 2)\n"
            "constraint valid(amount: Decimal(38, 38)) -> Bool:\n"
            "    return True\n"
            "derive keep(amount: Decimal(1, 0) | None) -> Decimal(10, 2) | None:\n"
            "    return amount\n"
            "shape Product:\n"
            "    price: Decimal(12, 2)\n"
            "    plain: Decimal\n"
            "    empty: Decimal()\n"
        )
        == ()
    )


def test_decimal_alias_chains_are_accepted() -> None:
    assert (
        check(
            "type Money = Decimal(12, 2)\n"
            "type Price = Money\n"
            "type OptionalPrice = Price\n"
            "type Label = Text(max = 255)\n"
            "shape Product:\n"
            "    direct: Decimal(12, 2) | None\n"
            "    money: Money\n"
            "    price: Price\n"
            "    optional: OptionalPrice | None\n"
            "    label: Label\n"
        )
        == ()
    )


def test_invalid_decimal_precision_is_the_only_diagnostic() -> None:
    assert codes(
        "type Label = Text(max = 32)\n"
        "shape Product:\n"
        "    invalid: Decimal(0, 0)\n"
        "    plain: Decimal\n"
        "    empty: Decimal()\n"
        "    label: Label\n",
        None,
    ) == ["PIE-S2004"]


def test_unknown_and_cyclic_aliases_report_their_diagnostics() -> None:
    assert set(
        codes(
            "type Label = Text(max = 32)\n"
            "type Loop = Loop\n"
            "shape Product:\n"
            "    label: Label\n"
            "    missing: Missing\n"
            "    looped: Loop\n",
            None,
        )
    ) == {"PIE-S2002", "PIE-S2003"}


def test_decimal_precision_scale_carrier_does_not_expand_public_output_surfaces() -> (
    None
):
    source = (
        "shape Product:\n"
        "    price: Decimal(12, 2)\n"
        'source products: Product = postgres.table("products")\n'
        "table projected:\n"
        "    from products\n"
        "    select:\n"
        "        price\n"
    )

    assert output_types(source) == {"price": ("Decimal", "non_null")}
    _assert_public_documents_carry_no_precision_or_scale(source)


@pytest.mark.parametrize("precision,scale", ((39, 4), (65, 30), (65, 65)))
def test_extended_precision_is_accepted_at_every_site_and_alias(precision, scale):
    decimal = f"Decimal({precision}, {scale})"
    assert (
        check(
            f"type Money = {decimal}\n"
            "type Price = Money\n"
            "type OptionalPrice = Price\n"
            f"constraint valid(amount: {decimal}) -> Bool:\n    return True\n"
            f"derive keep(amount: {decimal} | None) -> {decimal} | None:\n"
            "    return amount\n"
            f"shape Product:\n    direct: {decimal} | None\n"
            "    price: OptionalPrice | None\n    plain: Decimal\n    empty: Decimal()\n"
        )
        == ()
    )


def test_direct_decimal_field_refs_keep_the_decimal_type_downstream() -> None:
    source = _table(
        _select("price", "qualified_tax = orders.tax") + "query downstream:\n"
        "    from projected\n"
        "    select:\n"
        "        price\n"
        "        qualified_tax\n"
    )
    expected = {
        "price": ("Decimal", "non_null"),
        "qualified_tax": ("Decimal", "non_null"),
    }

    assert output_types(source, "projected") == expected
    assert output_types(source, "downstream") == expected


def test_computed_let_and_alias_refs_keep_their_logical_types() -> None:
    source = _table(
        "query computed:\n"
        "    from orders\n"
        "    let gross = price\n"
        "    select:\n"
        "        let_value = gross\n"
        "        decimal_total = price + tax\n"
        "        decimal_int = price + amount\n"
        "        alias_money = money\n"
    )

    assert output_types(source) == {
        "let_value": ("Decimal", "non_null"),
        "decimal_total": ("Decimal", "non_null"),
        "decimal_int": ("Decimal", "non_null"),
        "alias_money": ("Money", "non_null"),
    }


def test_direct_and_computed_decimal_outputs_keep_the_decimal_type() -> None:
    assert output_types(
        _table(
            _select(
                "price", "decimal_total = price + tax", "decimal_int = price + amount"
            )
        )
    ) == {
        "price": ("Decimal", "non_null"),
        "decimal_total": ("Decimal", "non_null"),
        "decimal_int": ("Decimal", "non_null"),
    }


def test_decimal_int_and_decimal_decimal_expressions_stay_logical() -> None:
    assert output_types(
        _table(
            _select(
                "decimal_total = price + tax",
                "decimal_int = price + amount",
                "int_decimal = amount + price",
                "decimal_minus_int = price - amount",
            )
        )
    ) == dict.fromkeys(
        ("decimal_total", "decimal_int", "int_decimal", "decimal_minus_int"),
        ("Decimal", "non_null"),
    )


@pytest.mark.parametrize(
    ("projection", "expected_codes"),
    [
        ("value = price * score", ["PIE-S2105"]),
        ("value = price % score", ["PIE-S2105"]),
        ("value = price + score", ["PIE-S2105"]),
        ("value = score + price", ["PIE-S2105"]),
    ],
)
def test_deferred_decimal_operator_boundaries_stay_fail_closed(
    projection: str,
    expected_codes: list[str],
) -> None:
    assert codes(_table(_select(projection))) == expected_codes


@pytest.mark.parametrize("operator", ["/", "%"])
def test_decimal_quotients_and_remainders_are_decimals(operator: str) -> None:
    source = _table(_select(f"value = price {operator} amount"))

    assert check(source) == ()
    assert output_types(source) == {"value": ("Decimal", "nullable")}


@pytest.mark.parametrize("connector", ["postgres.table", "mysql.table"])
def test_decimal_int_products_and_signs_keep_logical_types(connector: str) -> None:
    source = _table(
        "query projected:\n    from orders\n    select:\n"
        "        product = price * amount\n"
        "        reverse = amount * price\n"
        "        positive = +price\n"
        "        negative = -price\n",
        connector,
    )

    assert output_types(source) == {
        "product": ("Decimal", "non_null"),
        "reverse": ("Decimal", "non_null"),
        "positive": ("Decimal", "non_null"),
        "negative": ("Decimal", "non_null"),
    }
