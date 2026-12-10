from __future__ import annotations

from pathlib import Path

import pytest

import _pietto_cli_public as cli
from pietto.ast_nodes import Script
from pietto.ast_nodes import SourceDef
from pietto.parser_api import parse_source
from pietto.semantic import RowSchema
from pietto.semantic import SemanticResult
from pietto.semantic import analyze


def _diagnostics(tmp_path: Path, source: str, *options: str) -> list[dict]:
    return cli.check(tmp_path, source, *options).json["diagnostics"]


def _messages(tmp_path: Path, source: str, code: str) -> list[tuple[str, str]]:
    return [
        (d["severity"], d["message"])
        for d in _diagnostics(tmp_path, source)
        if d["code"] == code
    ]


def _source_fields(tmp_path: Path, source: str) -> dict[str, list[tuple]]:
    """Each source's row schema in `pietto explain`: field name, type, nullability, line."""
    cli.source(tmp_path, source)
    document = cli.run("explain", "main.pietto", "--format", "json", cwd=tmp_path).json
    return {
        item["name"]: [
            (
                field["name"],
                field["type"]["name"],
                field["type"]["kind"],
                field["type"]["canonical_name"],
                field["nullability"],
                field["location"]["line"],
            )
            for field in item["schema"]["fields"]
        ]
        for item in document["metadata"]["sources"]
    }


def test_typed_source_builds_known_ordered_row_schema(tmp_path: Path) -> None:
    source = (
        "shape User:\n"
        "    id: UUID\n"
        "    email: Text | None\n"
        'source users: User = postgres.table("public.users")\n'
    )

    assert _diagnostics(tmp_path, source) == []
    assert _source_fields(tmp_path, source) == {
        "users": [
            ("id", "UUID", "builtin", "UUID", "non_null", 2),
            ("email", "Text", "builtin", "Text", "nullable", 3),
        ]
    }


def test_source_row_field_preserves_user_resolved_type(tmp_path: Path) -> None:
    source = (
        "type Email = Text\n"
        "shape User:\n"
        "    email: Email | None\n"
        'source users: User = postgres.table("public.users")\n'
    )

    assert _source_fields(tmp_path, source) == {
        "users": [("email", "Email", "type_alias", "Text", "nullable", 3)]
    }


def test_missing_source_shape_reports_p2303_and_unknown_schema(
    tmp_path: Path,
) -> None:
    source = 'source users: Missing = postgres.table("public.users")\n'

    assert _messages(tmp_path, source, "PIE-S2303") == [
        ("error", "Unknown source shape: Missing")
    ]


@pytest.mark.parametrize(
    ("definition", "name"),
    [
        ("type User = Text\n", "User"),
        ("enum User:\n    active\n", "User"),
        ("", "Text"),
    ],
)
def test_source_shape_must_refer_to_shape(
    tmp_path: Path, definition: str, name: str
) -> None:
    source = f'{definition}source users: {name} = postgres.table("public.users")\n'

    assert _messages(tmp_path, source, "PIE-S2303") == [
        ("error", f"Source shape must refer to a shape: {name}")
    ]


@pytest.mark.parametrize(
    ("mode", "expected"),
    [
        ("loose", []),
        ("checked", [("PIE-S2303", "warning")]),
        ("strict", [("PIE-S2303", "error")]),
    ],
)
def test_untyped_source_mode_policy(
    tmp_path: Path, mode: str, expected: list[tuple[str, str]]
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        'source events = postgres.table("public.events")\n',
        "--check-mode",
        mode,
    )

    assert [(d["code"], d["severity"]) for d in diagnostics] == expected


def test_untyped_source_diagnostic_uses_source_span(tmp_path: Path) -> None:
    (diagnostic,) = _diagnostics(
        tmp_path, 'source events = postgres.table("public.events")\n'
    )

    assert diagnostic["location"] == {
        "path": "main.pietto",
        "line": 1,
        "column": 1,
        "end_line": 1,
        "end_column": 48,
    }


def test_source_checking_continues_after_invalid_source(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "shape User:\n"
        "    id: UUID\n"
        'source missing: Missing = postgres.table("missing")\n'
        'source users: User = postgres.table("users")\n'
        'source raw = postgres.table("raw")\n',
    )

    assert [(d["location"]["line"], d["code"], d["severity"]) for d in diagnostics] == [
        (3, "PIE-S2303", "error"),
        (5, "PIE-S2303", "warning"),
    ]


def test_unknown_schema_sources_have_no_fields_beside_known_ones(
    tmp_path: Path,
) -> None:
    source = (
        "shape User:\n"
        "    id: UUID\n"
        'source users: User = postgres.table("users")\n'
        'source raw = postgres.table("raw")\n'
    )

    assert _source_fields(tmp_path, source) == {
        "users": [("id", "UUID", "builtin", "UUID", "non_null", 2)],
        "raw": [],
    }


def test_table_and_query_expressions_keep_existing_semantic_behavior(
    tmp_path: Path,
) -> None:
    source = (
        "shape User:\n"
        "    id: UUID\n"
        'source users: User = postgres.table("users")\n'
        "table projected:\n"
        "    from users\n"
        '    where matches("value", "value")\n'
        "    select:\n"
        '        computed = lower("value")\n'
        "query output:\n"
        "    from projected\n"
        "    select:\n"
        '        recomputed = trim("value")\n'
    )

    assert _diagnostics(tmp_path, source) == []
    assert list(_source_fields(tmp_path, source)) == ["users"]


def test_source_schema_mappings_are_readonly() -> None:
    result = analyze(
        _parse(
            'shape User:\n    id: UUID\nsource users: User = postgres.table("users")\n'
        )
    )
    source = _source(result, "users")
    schema = result.model.source_row_schemas[source]

    with pytest.raises(TypeError):
        result.model.source_row_schemas[source] = RowSchema()  # type: ignore[index]
    with pytest.raises(TypeError):
        schema.fields["other"] = schema.fields["id"]  # type: ignore[index]


def _parse(source: str, *, path: Path | None = None) -> Script:
    result = parse_source(source, path=path)
    assert result.diagnostics == ()
    assert result.ast is not None
    return result.ast


def _source(result: SemanticResult, name: str) -> SourceDef:
    definition = result.model.relation_symbols[name]
    assert isinstance(definition, SourceDef)
    return definition
