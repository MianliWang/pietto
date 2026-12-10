from __future__ import annotations

import pytest

from _pietto_semantic_public import check, checked


def test_constraint_returning_bool_has_no_signature_diagnostic() -> None:
    result = checked(
        'constraint valid(email: Text) -> Bool:\n    return matches(email, ".+@.+")\n'
    )

    assert result.diagnostics == ()


def test_constraint_returning_text_reports_pie_s2401() -> None:
    result = checked("constraint label(email: Text) -> Text:\n    return True\n")

    assert [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2401",
            "error",
            "Constraint label must return Bool",
        )
    ]


def test_constraint_bool_alias_uses_canonical_expansion() -> None:
    result = checked(
        "type Predicate = Bool\nconstraint valid() -> Predicate:\n    return True\n"
    )

    # The alias expands to Bool, so no PIE-S2401.
    assert result.diagnostics == ()


def test_unknown_constraint_return_type_suppresses_pie_s2401() -> None:
    result = checked("constraint valid() -> Missing:\n    return True\n")

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2002"]


def test_valid_derive_signature_has_no_callable_diagnostic() -> None:
    result = checked("derive normalize(value: Text) -> Text:\n    return value\n")

    assert result.diagnostics == ()


def test_derive_unknown_return_type_relies_on_pie_s2002() -> None:
    result = checked("derive normalize(value: Text) -> Missing:\n    return value\n")

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2002"]


def test_duplicate_constraint_parameter_reports_pie_s2001() -> None:
    result = checked(
        "constraint equal(value: Text, value: Text) -> Bool:\n    return True\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2001",
            "Duplicate parameter name in constraint equal: value",
        )
    ]


def test_duplicate_derive_parameter_reports_pie_s2001() -> None:
    result = checked(
        "derive choose(value: Text, value: Text) -> Text:\n    return value\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2001",
            "Duplicate parameter name in derive choose: value",
        )
    ]


def test_duplicate_parameter_diagnostic_uses_later_parameter_span() -> None:
    (diagnostic,) = check(
        "derive choose(value: Text, value: Text) -> Text:\n    return value\n",
        name="callables.pietto",
    )

    # The later `value: Text`, line 1 columns 28 to 39.
    assert diagnostic.code == "PIE-S2001"
    assert diagnostic.location == ("callables.pietto", 1, 28, 1, 39)


def test_multiple_callable_diagnostics_follow_source_order() -> None:
    result = checked(
        "constraint first() -> Text:\n"
        "    return True\n"
        "derive second(value: Text, value: Text) "
        "-> Text:\n"
        "    return value\n"
        "constraint third() -> Int:\n"
        "    return True\n"
    )

    assert [
        (diagnostic.location.line, diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (1, "PIE-S2401", "Constraint first must return Bool"),
        (3, "PIE-S2001", "Duplicate parameter name in derive second: value"),
        (5, "PIE-S2401", "Constraint third must return Bool"),
    ]


def test_user_defined_callable_calls_remain_unsupported() -> None:
    result = checked(
        "constraint valid(value: Text) -> Bool:\n"
        "    return unknown_constraint(value)\n"
        "derive normalize(value: Text) -> Text:\n"
        "    return unknown_derive(value)\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [
        ("PIE-S2103", "Unknown function: unknown_constraint"),
        ("PIE-S2103", "Unknown function: unknown_derive"),
    ]


# A declared name says so even where a SQL habit has a hint of its own.
@pytest.mark.parametrize(
    ("constraint", "derive"),
    (("valid", "normalized"), ("length", "mean")),
    ids=("own_names", "habit_names"),
)
def test_a_call_of_a_constraint_or_derive_says_it_cannot_be_called(
    constraint: str, derive: str
) -> None:
    result = checked(
        'shape Item:\n    label: Text\nsource items: Item = postgres.table("items")\n'
        f"constraint {constraint}(x: Text) -> Bool:\n"
        "    return x like '%a%'\n"
        f"derive {derive}(x: Text) -> Text:\n"
        "    return lower(x)\n"
        f"query q:\n    from items\n    where {constraint}(label)\n"
        f"    select:\n        n = {derive}(label)\n"
    )

    assert [
        (d.code, d.location.line, d.location.column, d.message)
        for d in result.diagnostics
    ] == [
        (
            "PIE-S2103",
            10,
            11,
            f"Unknown function: {constraint}; {constraint} is a constraint, which "
            "cannot be called; write a `def` instead",
        ),
        (
            "PIE-S2103",
            12,
            13,
            f"Unknown function: {derive}; {derive} is a derive, which cannot be "
            "called; write a `def` instead",
        ),
    ]
