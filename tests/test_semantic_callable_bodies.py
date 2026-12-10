from __future__ import annotations

from _pietto_semantic_public import check, checked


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
