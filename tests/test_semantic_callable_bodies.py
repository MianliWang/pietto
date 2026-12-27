from __future__ import annotations

import pytest

from _pietto_semantic_public import check, checked, codes, output_types


def test_valid_derive_body_uses_parameter_environment() -> None:
    result = checked(
        "derive normalized_email(email: Text) -> Text:\n    return lower(trim(email))\n"
    )

    # The body's Text type matches the declared return type: no PIE-S2402.
    assert result.diagnostics == ()


def test_derive_body_type_mismatch_reports_pie_s2402() -> None:
    diagnostics = check(
        "derive normalized_email(email: Text) -> Text:\n"
        '    return matches(email, ".+@.+")\n',
        name="callable-bodies.pietto",
    )

    assert [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in diagnostics
    ] == [
        (
            "PIE-S2402",
            "error",
            "Derive normalized_email body type does not match declared return type",
        )
    ]
    # The body expression, line 2 columns 12 to 35.
    assert diagnostics[0].location == ("callable-bodies.pietto", 2, 12, 2, 35)


def test_derive_unknown_name_suppresses_body_mismatch() -> None:
    result = checked(
        "derive normalized_email(email: Text) -> Text:\n    return missing\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_unknown_parameter_type_suppresses_body_mismatch() -> None:
    result = checked("derive identity(value: Missing) -> Text:\n    return value\n")

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2002"]


def test_valid_constraint_body_returns_bool() -> None:
    result = checked(
        "constraint valid_email(email: Text) -> Bool:\n"
        '    return matches(email, ".+@.+")\n'
    )

    assert result.diagnostics == ()


def test_constraint_text_body_reports_pie_s2402() -> None:
    result = checked("constraint valid_email(email: Text) -> Bool:\n    return email\n")

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2402",
            "Constraint valid_email body type does not match declared Bool return type",
        )
    ]


def test_constraint_unknown_body_suppresses_pie_s2402() -> None:
    result = checked(
        "constraint valid_email(email: Text) -> Bool:\n    return missing\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_parameter_and_return_aliases_use_canonical_types() -> None:
    result = checked(
        "type Email = Text\n"
        "type NormalizedEmail = Email\n"
        "type Predicate = Bool\n"
        "derive normalized_email(email: Email) "
        "-> NormalizedEmail:\n"
        "    return lower(trim(email))\n"
        "constraint valid_email(email: Email) "
        "-> Predicate:\n"
        '    return matches(email, ".+@.+")\n'
    )

    # Both aliases expand to the builtin the bodies have: no PIE-S2402.
    assert result.diagnostics == ()


def test_wrong_builtin_arguments_suppress_body_mismatch() -> None:
    result = checked(
        "derive normalized_count(count: Int) -> Text:\n    return lower(count)\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2104",
            "Invalid argument type for function lower at position 1: "
            "expected Text, got Int",
        )
    ]


def test_duplicate_parameter_diagnostic_still_applies() -> None:
    result = checked(
        "derive choose(value: Text, value: Text) -> Text:\n    return value\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2001"]


ROWS = (
    "shape Row:\n"
    "    id: Int\n"
    "    qty: Int\n"
    "    fee: Int | None\n"
    "    price: Decimal(9, 2)\n"
    "    weight: Float\n"
    "    paid: Bool\n"
    "    late: Bool | None\n"
    "    name: Text\n"
    "    at: Timestamp\n"
    'source rows: Row = postgres.table("rows")\n'
    "K: Int = 2\n"
)
NEVER_NONE = (
    "qty + 1",
    "price * qty - 1.50",
    "-(weight * 2.0)",
    "+qty",
    "qty > 1",
    "1 <= qty <= 5",
    "at < at + hours(1)",
    "paid and qty > 1",
    "paid or not paid",
    "not (qty == id)",
    "Float(qty + 1)",
    "abs(qty - id)",
    "coalesce(fee, qty + 1)",
    "qty + 1 if qty > 1 else 0",
    'name like "a%"',
    "at + days(1)",
    "at - at",
    # A number other than 0 that the query writes there, under any sign.
    "qty / 2",
    "qty % -7",
    "qty / +3",
    "weight / 0.5",
    "price / 2",
    "price % 1.5",
    "(at - at) / 3",
)
MAY_BE_NONE = (
    "fee + 1",
    "fee > 1",
    "fee / 2",
    "1 <= fee <= 5",
    "1 <= qty <= fee",
    "paid and late",
    "late or paid",
    "not late",
    "qty / 0",
    "qty % 0",
    "weight / 0.0",
    "price / 0.00",
    "price / -0",
    "qty / id",
    "price % qty",
    "qty / (1 + 1)",
    # `--set` gives a constant another value, and a `let` is no number here.
    "qty / K",
    "qty / two",
    "nullif(qty, 0)",
)


def _nullability(expression: str) -> set[str]:
    """What `explain` says of the value as an output, through a `let`, and one query
    later under a name."""
    source = ROWS + (
        "table early:\n"
        "    from rows\n"
        "    let two = 2\n"
        f"    let named = {expression}\n"
        "    select:\n"
        "        id\n"
        f"        plain = {expression}\n"
        "        named\n"
        "query later:\n"
        "    from early\n"
        "    select:\n"
        "        id\n"
        "        read = plain\n"
        "        twice = named\n"
    )
    result = checked(source)
    assert [d for d in result.diagnostics if d.severity == "error"] == [], expression
    early = output_types(source, "early")
    later = output_types(source, "later")
    return {early["plain"][1], early["named"][1], later["read"][1], later["twice"][1]}


@pytest.mark.parametrize("expression", NEVER_NONE)
def test_an_operator_over_values_that_are_never_none_is_never_none(
    expression: str,
) -> None:
    assert _nullability(expression) == {"non_null"}


@pytest.mark.parametrize("expression", MAY_BE_NONE)
def test_an_operator_that_can_give_none_says_so(expression: str) -> None:
    assert _nullability(expression) == {"nullable"}


def test_a_value_of_unknown_nullability_keeps_it_through_an_operator() -> None:
    assert _nullability('matches(name, "a") and paid') == {"unknown"}
    assert _nullability('matches(name, "a") and late') == {"nullable"}


def test_a_def_takes_a_computed_value_that_is_never_none_in_every_place() -> None:
    """In a body, over a `let` and over an earlier query, nested calls too."""
    source = ROWS + (
        "def twice(x: Int) -> Int: return x * 2\n"
        "def flag(b: Bool) -> Bool: return not b\n"
        "def half(x: Float) -> Float: return x / 2.0\n"
        "def both(a: Bool, b: Bool) -> Bool: return a and b\n"
        "def near(x: Int) -> Bool: return flag(twice(x + 1) % 7 != 0)\n"
        "table packs:\n"
        "    from rows\n"
        "    let big = qty > 1\n"
        "    where flag(big)\n"
        "    select:\n"
        "        id\n"
        "        h = half(Float(qty))\n"
        "        lot = both(big, near(qty))\n"
        "        n = twice(twice(qty)) - 1\n"
        "query q:\n"
        "    from packs\n"
        "    select id, other = flag(lot), m = twice(n / 3)\n"
    )
    assert codes(source) == []
    assert set(output_types(source, "q").values()) == {
        ("Int", "non_null"),
        ("Bool", "non_null"),
    }


@pytest.mark.parametrize(
    ("argument", "actual"),
    (
        ("qty / id", "Int | None"),
        ("qty / K", "Int | None"),
        ("qty % 0", "Int | None"),
        ("fee + 1", "Int | None"),
    ),
)
def test_a_def_refuses_a_computed_value_that_may_be_none(
    argument: str, actual: str
) -> None:
    source = ROWS + (
        "def twice(x: Int) -> Int: return x * 2\n"
        f"query q:\n    from rows\n    select id, v = twice({argument})\n"
    )
    assert [
        d.message for d in checked(source).diagnostics if d.severity == "error"
    ] == [
        f"Invalid argument for def twice at position 1 (x): expected Int, got {actual}"
    ]
