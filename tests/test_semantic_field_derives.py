from __future__ import annotations

from _pietto_semantic_check import check


def test_valid_field_derive_uses_same_shape_fields_and_builtins() -> None:
    # A derive body of another type than its field's is PIE-S2402.
    result = check(
        "shape User:\n    email: Text\n    email_norm: Text derive lower(trim(email))\n"
    )

    assert result.diagnostics == ()


def test_field_derive_can_reference_later_field() -> None:
    result = check(
        "shape User:\n    email_norm: Text derive lower(email)\n    email: Text\n"
    )

    assert result.diagnostics == ()


def test_field_derive_type_mismatch_reports_pie_s2402_at_expression() -> None:
    result = check(
        "shape User:\n    email: Text\n    is_valid: Bool derive lower(email)\n",
        "field-derives.pietto",
    )

    assert [
        (diagnostic.code, diagnostic.severity, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (
            "PIE-S2402",
            "error",
            "Field derive body type does not match field type: is_valid",
        )
    ]
    diagnostic = result.diagnostics[0]
    # At the derive expression `lower(email)`.
    assert diagnostic.location.path == "field-derives.pietto"
    assert (
        diagnostic.location.line,
        diagnostic.location.column,
        diagnostic.location.end_line,
        diagnostic.location.end_column,
    ) == (3, 27, 3, 39)


def test_unknown_field_derive_function_suppresses_pie_s2402() -> None:
    result = check(
        "shape User:\n    email: Text\n    email_norm: Text derive normalize(email)\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2103"]


def test_unknown_field_reference_reports_pie_s2102_without_mismatch() -> None:
    result = check("shape User:\n    email_norm: Text derive lower(missing)\n")

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2102"]


def test_unknown_declared_field_type_suppresses_pie_s2402() -> None:
    result = check(
        "shape User:\n    email: Text\n    email_norm: Missing derive lower(email)\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2002"]


def test_field_derive_aliases_use_canonical_types() -> None:
    result = check(
        "type Email = Text\n"
        "type NormalizedEmail = Email\n"
        "shape User:\n"
        "    email: Email\n"
        "    email_norm: NormalizedEmail derive lower(trim(email))\n"
    )

    assert result.diagnostics == ()


def test_multiple_field_derive_mismatches_follow_source_order() -> None:
    result = check(
        "shape User:\n"
        "    email: Text\n"
        "    is_valid: Bool derive lower(email)\n"
        "    email_length: Int derive lower(email)\n"
    )

    assert [
        (diagnostic.location.line, diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
    ] == [
        (
            3,
            "PIE-S2402",
            "Field derive body type does not match field type: is_valid",
        ),
        (
            4,
            "PIE-S2402",
            "Field derive body type does not match field type: email_length",
        ),
    ]
