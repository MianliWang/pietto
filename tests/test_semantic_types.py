from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli


def _diagnostics(tmp_path: Path, source: str, *options: str) -> list[dict]:
    return cli.check(tmp_path, source, *options).json["diagnostics"]


def test_unknown_type_reports_p2002_and_records_placeholder(tmp_path: Path) -> None:
    diagnostics = _diagnostics(tmp_path, "type Value = Missing\n")

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        ("PIE-S2002", "error", "Unknown type: Missing")
    ]


@pytest.mark.parametrize(
    ("written", "meant"),
    [
        ("INT", "Int"),
        ("TEXT", "Text"),
        ("DATE", "Date"),
        ("TIMESTAMP", "Timestamp"),
        ("DECIMAL(10, 2)", "Decimal"),
        ("FLOAT", "Float"),
        ("BOOL", "Bool"),
        ("BYTES", "Bytes"),
        ("JSON", "Json"),
        ("jsonb", "Json"),
        ("uuid", "UUID"),
        # `time` is no built-in type in another case, and near none.
        ("TIME", None),
    ],
)
def test_an_sql_type_in_any_case_names_the_built_in_type(
    tmp_path: Path, written: str, meant: str | None
) -> None:
    (diagnostic,) = _diagnostics(tmp_path, f"shape S:\n    a: {written}\n")

    hint = None if meant is None else f"did you mean `{meant}`?"
    name = written.partition("(")[0]
    assert diagnostic["suggestion"] == hint
    assert diagnostic["message"] == f"Unknown type: {name}" + (
        "" if hint is None else f"; {hint}"
    )
    if meant is not None:
        source = f"shape S:\n    a: {written.replace(name, meant)}\n"
        assert _diagnostics(tmp_path, source) == []


def test_unknown_type_diagnostic_uses_type_expression_span(tmp_path: Path) -> None:
    (diagnostic,) = _diagnostics(tmp_path, "type Value = Missing\n")

    assert diagnostic["location"] == {
        "path": "main.pietto",
        "line": 1,
        "column": 14,
        "end_line": 1,
        "end_column": 21,
    }


def test_cast_like_call_to_an_unknown_type_is_an_unknown_function(
    tmp_path: Path,
) -> None:
    # `cast(value as T)` is retired and `Float(value)` is the only cast, so a
    # call spelled with an unknown type name is an unknown function.
    diagnostics = _diagnostics(
        tmp_path,
        "shape User:\n"
        "    count: Int\n"
        'source users: User = postgres.table("users")\n'
        "table projected:\n"
        "    from users\n"
        "    select:\n"
        "        value = Missing(count)\n",
    )

    assert [
        (d["code"], d["message"], d["location"]["line"], d["location"]["column"])
        for d in diagnostics
    ] == [("PIE-S2103", "Unknown function: Missing", 7, 17)]


def test_valid_cast_target_is_not_a_declaration_nullability_warning(
    tmp_path: Path,
) -> None:
    assert (
        _diagnostics(
            tmp_path,
            "shape User:\n"
            "    count: Int\n"
            'source users: User = postgres.table("users")\n'
            "table projected:\n"
            "    from users\n"
            "    select:\n"
            "        value = Float(count)\n",
        )
        == []
    )


def test_unknown_type_does_not_stop_unrelated_resolution(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path, "shape Values:\n    missing: Missing\n    text: Text\n"
    )

    assert [d["code"] for d in diagnostics] == ["PIE-S2002"]


# A bare type is never None, so no check mode reports it (the implicit
# nullability diagnostic PIE-S2005 is retired).
@pytest.mark.parametrize("mode", ["loose", "checked", "strict"])
def test_implicit_nullability_mode_policy(tmp_path: Path, mode: str) -> None:
    assert _diagnostics(tmp_path, "type Age = Int\n", "--check-mode", mode) == []


# An alias names a non-null type, so nullability is stated where the alias is
# used: `Age | None` and a bare `Age` are both accepted.
@pytest.mark.parametrize("syntax", ["| None", ""])
def test_explicit_nullability_has_no_p2005(tmp_path: Path, syntax: str) -> None:
    source = f"type Age = Int\nshape Person:\n    age: Age {syntax}".rstrip() + "\n"

    assert _diagnostics(tmp_path, source) == []


def test_duplicate_symbol_diagnostic_still_works_with_type_resolution(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(tmp_path, "type Value = Int\ntype Value = Text\n")

    assert [d["code"] for d in diagnostics] == ["PIE-S2001"]


def test_type_and_duplicate_diagnostics_follow_source_order(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "type First = Missing\ntype Value = Decimal(0, 0)\ntype Value = Text\n",
    )

    assert [(d["location"]["line"], d["code"]) for d in diagnostics] == [
        (1, "PIE-S2002"),
        (2, "PIE-S2004"),
        (3, "PIE-S2001"),
    ]
