from __future__ import annotations

import pytest

from _pietto_semantic_expressions import analysis

SOURCE = (
    "shape User:\n"
    "    id: UUID\n"
    "    email: Text | None\n"
    'source users: User = postgres.table("users")\n'
)


def test_bare_field_projection_keeps_field_name_and_type() -> None:
    result = analysis(
        SOURCE + "table projected:\n    from users\n    select:\n        email\n"
    )
    schema = result.schema("projected")

    assert list(schema) == ["email"]
    assert schema["email"].resolved_type.name == "Text"
    assert schema["email"].nullability == "nullable"
    assert result.diagnostics == ()


def test_explicit_alias_becomes_output_name_with_expression_type() -> None:
    result = analysis(
        SOURCE + "query projected:\n"
        "    from users\n"
        "    select:\n"
        "        email_norm = lower(trim(email))\n"
    )
    schema = result.schema("projected")

    assert list(schema) == ["email_norm"]
    assert schema["email_norm"].resolved_type.name == "Text"
    assert schema["email_norm"].nullability == "nullable"
    assert result.diagnostics == ()


def test_bare_dotted_name_uses_last_segment_as_output_name() -> None:
    result = analysis(
        SOURCE + "table projected:\n    from users\n    select:\n        users.email\n"
    )
    schema = result.schema("projected")

    assert list(schema) == ["email"]
    assert schema["email"].resolved_type.name == "Text"
    assert schema["email"].nullability == "nullable"
    assert result.diagnostics == ()


def test_projection_output_order_excludes_unnamed_computed_expression() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        "        normalized = lower(email)\n"
        "        lower(email)\n"
        "        users.email\n",
        "--check-mode",
        "loose",
    )
    schema = result.schema("projected")

    assert list(schema) == ["id", "normalized", "email"]
    assert result.diagnostics == ()


def test_duplicate_bare_field_outputs_report_pie_s2305() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "        email\n"
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-S2305"]


def test_alias_conflicting_with_bare_output_reports_pie_s2305() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        email\n"
        "        email = lower(email)\n"
    )

    assert [
        (diagnostic.code, diagnostic.message) for diagnostic in result.diagnostics
    ] == [("PIE-S2305", "Duplicate projection field: email")]
    # The schema kept under this error is not public: explain prints none.
    assert result.fields == {}


@pytest.mark.parametrize(
    ("mode", "expected"),
    [
        ("loose", ()),
        ("checked", (("PIE-S2304", "warning"),)),
        ("strict", (("PIE-S2304", "error"),)),
    ],
)
@pytest.mark.parametrize("keyword", ["table", "query"])
def test_unnamed_computed_projection_mode_policy(
    mode: str,
    expected: tuple[tuple[str, str], ...],
    keyword: str,
) -> None:
    result = analysis(
        SOURCE + f"{keyword} projected:\n"
        "    from users\n"
        "    select:\n"
        "        lower(trim(email))\n",
        "--check-mode",
        mode,
    )

    assert (
        tuple(
            (diagnostic.code, diagnostic.severity) for diagnostic in result.diagnostics
        )
        == expected
    )
    # A known schema with no field; explain prints none under an error.
    assert result.fields == ({} if mode == "strict" else {"projected": {}})


def test_unnamed_computed_projection_diagnostic_uses_item_span() -> None:
    (diagnostic,) = analysis(
        SOURCE + "table projected:\n    from users\n    select:\n        lower(email)\n"
    ).diagnostics

    assert diagnostic.code == "PIE-S2304"
    # The span of the select item `lower(email)`.
    line = SOURCE.count("\n") + 4
    assert diagnostic.location == (line, 9, line, 21)


def test_complex_projection_with_alias_has_no_pie_s2304() -> None:
    result = analysis(
        SOURCE + "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        email_norm = lower(trim(email))\n",
        "--check-mode",
        "strict",
    )

    assert result.diagnostics == ()


def test_unknown_input_schema_preserves_names_without_field_cascade() -> None:
    result = analysis(
        'source raw = postgres.table("raw")\n'
        "table projected:\n"
        "    from raw\n"
        "    select:\n"
        "        missing\n"
        "        normalized = unknown_call(missing)\n",
        "--check-mode",
        "loose",
    )

    # No field cascade; an unknown function name does not depend on the row.
    assert [
        (d.code, d.message, d.location.line, d.location.column)
        for d in result.diagnostics
    ] == [("PIE-S2103", "Unknown function: unknown_call", 6, 22)]
    # Under an error explain prints no schema: the unknown schema is not public.
    assert result.fields == {}
