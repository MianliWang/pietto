from __future__ import annotations

from pathlib import Path

import _pietto_cli_public as cli


def _diagnostics(tmp_path: Path, source: str, *options: str) -> list[dict]:
    return cli.check(tmp_path, source, *options).json["diagnostics"]


def _definitions(tmp_path: Path, source: str) -> list[tuple[str, str]]:
    cli.source(tmp_path, source)
    document = cli.run("explain", "main.pietto", "--format", "json", cwd=tmp_path).json
    assert document["diagnostics"] == []
    return [
        (item["name"], item["kind"]) for item in document["metadata"]["definitions"]
    ]


def test_unique_definitions_populate_expected_namespaces(tmp_path: Path) -> None:
    source = (
        "type Age = Int\n"
        "enum Status:\n"
        "    active\n"
        "shape User:\n"
        "    id: UUID\n"
        "derive normalize(value: Text) -> Text:\n"
        "    return value\n"
        "constraint valid(value: Text) -> Bool:\n"
        "    return True\n"
        'source users: User = postgres.table("public.users")\n'
        "table active_users:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        "query output:\n"
        "    from active_users\n"
        "    select:\n"
        "        id\n"
    )

    assert _diagnostics(tmp_path, source) == []
    assert _definitions(tmp_path, source) == [
        ("Age", "type"),
        ("Status", "enum"),
        ("User", "shape"),
        ("normalize", "derive"),
        ("valid", "constraint"),
        ("users", "source"),
        ("active_users", "table"),
        ("output", "query"),
    ]


def test_duplicate_shape_reports_p2001(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path, "shape User:\n    id: UUID\nshape User:\n    email: Text\n"
    )

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        ("PIE-S2001", "error", "Duplicate symbol name in type namespace: User")
    ]


def test_source_and_table_names_duplicate_in_relation_namespace(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        'source users = postgres.table("public.users")\n'
        "table users:\n"
        "    from users\n"
        "    select:\n"
        "        id\n",
        "--check-mode",
        "loose",
    )

    assert [(d["code"], d["message"]) for d in diagnostics] == [
        ("PIE-S2001", "Duplicate symbol name in relation namespace: users")
    ]


def test_derive_and_constraint_names_duplicate_in_callable_namespace(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "derive normalize_email(email: Text) -> Text:\n"
        "    return lower(email)\n"
        "constraint normalize_email(email: Text) -> Bool:\n"
        "    return email is not None\n",
    )

    assert [(d["code"], d["message"]) for d in diagnostics] == [
        ("PIE-S2001", "Duplicate symbol name in callable namespace: normalize_email")
    ]


def test_same_name_across_namespaces_is_allowed(tmp_path: Path) -> None:
    source = (
        "shape User:\n"
        "    id: UUID\n"
        "derive User(value: Text) -> Text:\n"
        "    return value\n"
        'source User: User = postgres.table("public.users")\n'
    )

    assert _diagnostics(tmp_path, source) == []
    assert _definitions(tmp_path, source) == [
        ("User", "shape"),
        ("User", "derive"),
        ("User", "source"),
    ]


def test_multiple_duplicates_follow_source_order(tmp_path: Path) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "type Shared = Int\n"
        "type Shared = Text\n"
        "derive normalize(value: Text) -> Text:\n"
        "    return value\n"
        "constraint normalize(value: Text) -> Bool:\n"
        "    return True\n"
        'source rows = postgres.table("rows")\n'
        "query rows:\n"
        "    from rows\n"
        "    select:\n"
        "        id\n",
        "--check-mode",
        "loose",
    )

    assert [(d["location"]["line"], d["message"]) for d in diagnostics] == [
        (2, "Duplicate symbol name in type namespace: Shared"),
        (5, "Duplicate symbol name in callable namespace: normalize"),
        (8, "Duplicate symbol name in relation namespace: rows"),
    ]


def test_duplicate_diagnostic_uses_later_definition_span(tmp_path: Path) -> None:
    (diagnostic,) = _diagnostics(
        tmp_path, "shape User:\n    id: UUID\nshape User:\n    email: Text\n"
    )

    assert diagnostic["location"] == {
        "path": "main.pietto",
        "line": 3,
        "column": 1,
        "end_line": 4,
        "end_column": 16,
    }


def test_repeated_enum_member_reports_s2001_once_per_name_at_the_enum(
    tmp_path: Path,
) -> None:
    diagnostics = _diagnostics(
        tmp_path,
        "enum Status:\n    active\n    held\n    active\n    held\n    active\n"
        "enum Other:\n    active\n",
    )

    assert [(d["code"], d["severity"], d["message"]) for d in diagnostics] == [
        ("PIE-S2001", "error", "Duplicate member name in enum Status: active"),
        ("PIE-S2001", "error", "Duplicate member name in enum Status: held"),
    ]
    enum_span = {
        "path": "main.pietto",
        "line": 1,
        "column": 1,
        "end_line": 6,
        "end_column": 11,
    }
    assert [d["location"] for d in diagnostics] == [enum_span, enum_span]


def test_forward_reference_order_does_not_affect_collection(tmp_path: Path) -> None:
    source = (
        "table active_users:\n"
        "    from users\n"
        "    select:\n"
        "        id\n"
        'source users = postgres.table("public.users")\n'
    )

    assert _diagnostics(tmp_path, source, "--check-mode", "loose") == []


def test_symbol_collection_coexists_with_valid_builtin_calls(tmp_path: Path) -> None:
    source = (
        "shape Row:\n"
        "    id: UUID\n"
        'source input: Row = postgres.table("input")\n'
        "table projected:\n"
        "    from input\n"
        '    where matches("value", "value")\n'
        "    select:\n"
        '        computed = lower("value")\n'
        "query output:\n"
        "    from projected\n"
        "    select:\n"
        '        recomputed = trim("value")\n'
    )

    assert _diagnostics(tmp_path, source) == []
    assert [name for name, _ in _definitions(tmp_path, source)][-3:] == [
        "input",
        "projected",
        "output",
    ]
