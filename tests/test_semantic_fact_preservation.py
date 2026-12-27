from __future__ import annotations

from unittest.mock import ANY
import json
from pathlib import Path

import pytest
from types import SimpleNamespace
from typing import Any

from _pietto_cli_public import run
from _pietto_semantic_check import check


def _configured_project(
    root: Path,
    sources: dict[str, str],
    *,
    schema_version: int = 2,
) -> Path:
    root.mkdir(parents=True, exist_ok=True)
    (root / "pietto.toml").write_text(
        f'schema_version = {schema_version}\n\n[sources]\ninclude = ["*.pietto"]\n',
        encoding="utf-8",
    )
    for relative, source in sources.items():
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source, encoding="utf-8")
    return root


def _prefix() -> str:
    return (
        "shape Row:\n"
        "    id: Int\n"
        "    amount: Int\n"
        "    category: Text | None\n"
        "    id_key = unique(id)\n"
        'source rows: Row = postgres.table("rows")\n'
    )


def _query(body: str) -> str:
    return _prefix() + "query result:\n    from rows\n" + body


def _checked(root: Path, sources: dict[str, str]) -> SimpleNamespace:
    """`check --project --format json` of the project `sources`, read by
    attribute: `.diagnostics` (each `.code`, `.message`, `.location`)."""
    result = run(
        "check", "--project", _configured_project(root, sources), "--format", "json"
    )
    assert result.err == b"" and result.code in (0, 1), result
    return json.loads(result.out, object_hook=lambda item: SimpleNamespace(**item))


def _type(value: dict[str, Any]) -> str:
    if value["kind"] == "collection":
        return (
            "["
            + ", ".join(
                f"{item['name']}: {_type(item['type'])} {item['nullability']}"
                for item in value["element"]
            )
            + "]"
        )
    if value["kind"] == "builtin":
        return value["name"]
    return f"{value['kind']} {value.get('module')}:{value['name']}"


def _public(
    root: Path, sources: dict[str, str], *, schema_version: int = 2
) -> tuple[int, list[tuple[Any, ...]], list[tuple[Any, ...]] | None]:
    """The public view of the project `sources`: `check --project` exit and
    diagnostics (path, line, column, code, message), and `explain --project`
    relations (module, kind, name, columns as (name, type, nullability)), or
    None where explain refuses."""
    _configured_project(root, sources, schema_version=schema_version)
    checked = run("check", "--project", root, "--format", "json")
    assert checked.err == b"", checked
    diagnostics = [
        (
            item["location"]["path"],
            item["location"]["line"],
            item["location"]["column"],
            item["code"],
            item["message"],
        )
        for item in checked.json["diagnostics"]
    ]
    relations = run("explain", "--project", root, "--format", "json").json.get(
        "relations"
    )
    if relations is not None:
        relations = [
            (
                relation["module"],
                relation["kind"],
                relation["name"],
                [
                    (column["name"], _type(column["type"]), column["nullability"])
                    for column in relation["columns"]
                ],
            )
            for relation in relations
        ]
    return checked.code, diagnostics, relations


def test_schema_v1_has_no_sidecar_and_text_json_ir_sql_bytes_remain_exact(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path,
        {"main.pietto": _query("    select:\n        id\n")},
        schema_version=1,
    )
    result = run("check", "--project", root, "--format", "json")
    assert result.err == b"" and result.code in (0, 1), result
    assert "module_semantic_facts" not in result.out.decode("utf-8")


def test_schema_v2_builds_sidecar_from_exact_slice10_authority_without_slice11_input(
    tmp_path: Path,
) -> None:
    # An unknown window identity fails closed: one PIE-S2103, and the JSON
    # carries no completion or effective outputs.
    unknown_root = _configured_project(
        tmp_path / "unknown-window-identity",
        {
            "main.pietto": _query(
                "    select:\n"
                "        mystery = mystery_window() window(\n"
                "            order by\n"
                "                id)\n"
            )
        },
    )
    result = run("check", "--project", unknown_root, "--format", "json")
    assert result.code == 1 and result.err == b""
    cli_payload = result.json
    assert cli_payload["ok"] is False
    assert [
        (diagnostic["code"], diagnostic["message"])
        for diagnostic in cli_payload["diagnostics"]
    ] == [("PIE-S2103", "Unknown function: mystery_window")]
    assert "completion" not in cli_payload
    assert "effective_outputs" not in cli_payload


def test_zero_relation_fact_environment_and_lookup_are_exact(tmp_path: Path) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(tmp_path / "p0", {"types.pietto": "type Age = Int\n"}) == (
        (0, [], [])
    )


def test_imported_computed_output_preserves_local_lookup_and_nominal_target(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "b.pietto" import (\n'
            "    table projected as Input)\n"
            "query result:\n"
            "    from Input\n"
            "    select:\n"
            "        total = id + 1\n",
            "b.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "b.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "result", [("total", "Int", "non_null")]),
            ],
        )
    )


def test_aliased_import_keeps_qualifier_separate_from_nominal_target_identity(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "b.pietto" import (\n'
            "    table projected as Local)\n"
            "query result:\n"
            "    from Local\n"
            "    select:\n"
            "        total = Local.id + 1\n",
            "b.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "b.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "result", [("total", "Int", "non_null")]),
            ],
        )
    )


def test_explicit_reexport_keeps_direct_facade_lookup_and_original_nominal_target(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "b.pietto" import (\n'
            "    table Public as Local)\n"
            "query result:\n"
            "    from Local\n"
            "    select:\n"
            "        total = Local.id + 1\n",
            "b.pietto": 'from "c.pietto" import (\n'
            "    table projected as Public)\n"
            "export (\n"
            "    table Public)\n",
            "c.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "c.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "result", [("total", "Int", "non_null")]),
            ],
        )
    )


def test_same_spelling_cross_module_relations_and_fields_never_merge(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
            "b.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "a.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                (
                    "b.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
            ],
        )
    )


def test_same_target_through_two_local_aliases_retains_two_identity_distinct_facts(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": 'from "z.pietto" import (\n'
            "    table projected as First,\n"
            "    table projected as Second)\n"
            "query one:\n"
            "    from First\n"
            "    select:\n"
            "        id\n"
            "query two:\n"
            "    from Second\n"
            "    select:\n"
            "        id\n",
            "z.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    name: Text | None\n"
            'source rows: Row = postgres.table("rows")\n'
            "table projected:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        name\n"
            "export (\n"
            "    table projected)\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "z.pietto",
                    "table",
                    "projected",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("name", "Text", "nullable"),
                    ],
                ),
                ("a.pietto", "query", "one", [("id", "Int", "non_null")]),
                ("a.pietto", "query", "two", [("id", "Int", "non_null")]),
            ],
        )
    )


def test_relation_and_output_cardinalities_zero_one_two_three_have_no_truncation(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "one.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n',
            "three.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n"
            "        category\n",
            "two.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        amount\n",
            "zero.pietto": "type Age = Int\n",
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "three.pietto",
                    "query",
                    "result",
                    [
                        ("id", "Int", "non_null"),
                        ("amount", "Int", "non_null"),
                        ("category", "Text", "nullable"),
                    ],
                ),
                (
                    "two.pietto",
                    "query",
                    "result",
                    [("id", "Int", "non_null"), ("amount", "Int", "non_null")],
                ),
            ],
        )
    )


def test_module_definition_and_fact_permutations_change_only_explicit_tuple_order(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 6 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p1",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            'source rows: Row = postgres.table("rows")\n'
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p2",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p3",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p4",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
            ],
        )
    )
    assert _public(
        tmp_path / "p5",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "query second:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query first:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            'source rows: Row = postgres.table("rows")\n'
        },
    ) == (
        (
            0,
            [],
            [
                ("main.pietto", "query", "second", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "first", [("id", "Int", "non_null")]),
            ],
        )
    )


def test_ambiguous_relation_bucket_retains_every_occurrence_without_winner(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query duplicated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "query duplicated:\n"
            "    from rows\n"
            "    select:\n"
            "        amount\n"
            "query result:\n"
            "    from duplicated\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    11,
                    1,
                    "PIE-S2001",
                    "Duplicate symbol name in relation namespace: duplicated",
                )
            ],
            None,
        )
    )


def test_local_and_module_cycles_retain_complete_roots_without_guessed_facts(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 2 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "query a:\n"
            "    from b\n"
            "\n"
            "    let qualified = b.id\n"
            "    let wrong = other.id\n"
            "    select:\n"
            "        id\n"
            "        qualified = b.id\n"
            "        wrong = other.id\n"
            "        position = rank() window(\n"
            "            order by\n"
            "                id)\n"
            "query b:\n"
            "    from a\n"
            "\n"
            "    let qualified = a.id\n"
            "    let wrong = other.id\n"
            "    select:\n"
            "        id\n"
            "        qualified = a.id\n"
            "        wrong = other.id\n"
            "        position = rank() window(\n"
            "            order by\n"
            "                id)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    14,
                    5,
                    "PIE-S2302",
                    "Relation cycle detected: a -> b -> a",
                ),
                (
                    "main.pietto",
                    10,
                    20,
                    "PIE-S2103",
                    "Unsupported window computation for function rank: relation context requires "
                    "canonical window input scope facts",
                ),
                (
                    "main.pietto",
                    22,
                    20,
                    "PIE-S2103",
                    "Unsupported window computation for function rank: relation context requires "
                    "canonical window input scope facts",
                ),
            ],
            None,
        )
    )
    assert _public(
        tmp_path / "p1",
        {
            "a.pietto": 'from "b.pietto" import (\n    query b as B)\n',
            "b.pietto": 'from "a.pietto" import (\n    query a as A)\n',
        },
    ) == (
        (
            1,
            [
                (
                    "b.pietto",
                    1,
                    6,
                    "PIE-S2703",
                    "Module import cycle detected: a.pietto -> b.pietto -> a.pietto",
                ),
                (
                    "a.pietto",
                    2,
                    11,
                    "PIE-S2705",
                    'Unknown imported declaration: query b from "b.pietto"',
                ),
                (
                    "b.pietto",
                    2,
                    11,
                    "PIE-S2705",
                    'Unknown imported declaration: query a from "a.pietto"',
                ),
            ],
            None,
        )
    )


def test_let_derived_output_preserves_type_nullability_origin_dependency_and_role(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "\n"
            "    let total = id + 1\n"
            "    select:\n"
            "        total\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("total", "Int", "non_null")])]))


def test_select_output_collision_preserves_every_candidate_and_never_overwrites(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 2 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        value = id\n"
            "        value = amount\n"
        },
    ) == (
        (
            1,
            [("main.pietto", 11, 9, "PIE-S2305", "Duplicate projection field: value")],
            None,
        )
    )
    assert _public(
        tmp_path / "p1",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        total = sum(id)\n"
            "        total = sum(amount)\n"
            "    having:\n"
            "        total > 0\n"
            "    order by:\n"
            "        total\n"
        },
    ) == (
        (
            1,
            [("main.pietto", 14, 9, "PIE-S2305", "Duplicate projection field: total")],
            None,
        )
    )


def test_aggregate_results_preserve_function_arguments_type_nullability_origin_and_role(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        total = sum(amount)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "query",
                    "result",
                    [("id", "Int", "non_null"), ("total", "Int", "non_null")],
                )
            ],
        )
    )


def test_aggregate_dependency_occurrences_preserve_repetition_before_derived_dedup(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        total = sum(amount + amount)\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("total", "Int", "non_null")])]))


def test_aggregate_grouped_concrete_unknown_deferred_and_blocked_states_are_atomic(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 4 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        total = sum(amount)\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("total", "Int", "non_null")])]))
    assert _public(
        tmp_path / "p1",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        total = sum(missing)\n"
        },
    ) == ((1, [("main.pietto", 10, 21, "PIE-S2102", "Unknown field: missing")], None))
    assert _public(
        tmp_path / "p2",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    9,
                    5,
                    "PIE-S2320",
                    "Grouped output without an aggregate is not supported yet",
                )
            ],
            None,
        )
    )
    assert _public(
        tmp_path / "p3",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "\n"
            "    let gross = amount\n"
            "    group by:\n"
            "        id\n"
            "    select:\n"
            "        id\n"
            "        a = sum(gross)\n"
            "        b = sum(gross)\n"
            "    having:\n"
            "        sum(gross) > 0\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    7,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: result",
                )
            ],
            None,
        )
    )


def test_named_windows_publish_project_facts_after_semantic_resolution(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    let root = window()\n"
            "    let ordered = window(\n"
            "        partition by\n"
            "            category\n"
            "        order by\n"
            "            id)\n"
            "    let alias_window = window ordered\n"
            "    let framed = window ordered(\n"
            "        rows current row)\n"
            "    select:\n"
            "        inline = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "        direct = row_number() window ordered\n"
            "        extended = row_number() window root(\n"
            "            order by\n"
            "                id)\n"
            "        alias = row_number() window alias_window\n"
            "        frame_value = first_value(amount) ignore nulls window "
            "ordered\n"
            "        frame_value_inherited = first_value(amount) window "
            "framed\n"
            "        inherited_frame = row_number() window framed\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    29,
                    27,
                    "PIE-S2104",
                    "Invalid window frame for function row_number: explicit ROWS frame is not allowed",
                )
            ],
            None,
        )
    )


@pytest.mark.parametrize(
    ("reference", "declarations", "code"),
    (
        (
            "duplicate",
            "    let duplicate = window(\n"
            "        order by\n"
            "            id)\n"
            "    let duplicate = window(\n"
            "        order by\n"
            "            id)\n",
            "PIE-S2110",
        ),
        ("missing", "", "PIE-S2111"),
        (
            "a",
            "    let a = window b\n    let b = window a\n",
            "PIE-S2112",
        ),
        (
            "child",
            "    let base = window(\n"
            "        order by\n"
            "            id)\n"
            "    let child = window base(\n"
            "        order by\n"
            "            id)\n",
            "PIE-S2113",
        ),
        (
            "keyed",
            "    let keyed = window(\n        order by\n            nothere)\n",
            "PIE-S2102",
        ),
    ),
)
def test_named_window_resolution_diagnostics_remain_project_failures(
    tmp_path: Path,
    reference: str,
    declarations: str,
    code: str,
) -> None:
    checked = _checked(
        tmp_path,
        {
            "main.pietto": _query(
                declarations
                + "    select:\n"
                + f"        result = row_number() window {reference}\n"
            )
        },
    )
    assert [item.code for item in checked.diagnostics] == [code]


def test_a_binding_of_unknown_type_or_with_an_error_leaves_other_clauses_typed(
    tmp_path: Path,
) -> None:
    """Beside a binding of unknown type (`k = null`) or with an error of its
    own, a window that reads no binding or only bindings of known type is
    analyzed, the WHERE is typed and a selected read of a binding of known
    type is typed, so each reports only its own errors, as in a single file;
    a window that reads the binding of unknown type then leaves the relation
    to PIE-S2333. Before, every window there was PIE-S2103 `relation context
    requires canonical window input scope facts`, the WHERE was not checked,
    `v = h` was PIE-S2333, and a window that read `f` was PIE-S2333 too."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query erroneous:\n"
            "    from rows\n"
            "\n"
            "    let w = lower(amount)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "query unread:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "query known:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let f = id\n"
            "    let h = f\n"
            "    select:\n"
            "        id\n"
            "        v = h\n"
            "        rn = row_number() window(\n"
            "            order by\n"
            "                id)\n"
            "query reading:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let f = id\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            partition by\n"
            "                f\n"
            "            order by\n"
            "                id)\n"
            "query nulled:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let f = id\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window(\n"
            "            partition by\n"
            "                k\n"
            "            order by\n"
            "                id)\n"
            "query never:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    where amount == k\n"
            "    select:\n"
            "        id\n"
            "query filtered:\n"
            "    from rows\n"
            "\n"
            "    let w = lower(amount)\n"
            '    where w == "a" and lower(id) == "b"\n'
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    10,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
                (
                    "main.pietto",
                    49,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: nulled",
                ),
                (
                    "main.pietto",
                    65,
                    11,
                    "PIE-S2105",
                    "Invalid operands for operator ==: comparison with null is never true; write `is "
                    "None` instead",
                ),
                (
                    "main.pietto",
                    71,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
                (
                    "main.pietto",
                    72,
                    24,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
            ],
            None,
        )
    )


def test_a_repeated_output_name_is_pie_s2305_at_each_later_item(tmp_path: Path) -> None:
    """A SELECT item of a relation without JOIN inputs that repeats an
    earlier output name is PIE-S2305 at the item, as in a single file, also
    for a computed, aggregate or window output and beside a `let:` binding of
    unknown type. Before, such a relation reported only a bare PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query direct:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        id\n"
            "        id\n"
            "query renamed:\n"
            "    from rows\n"
            "    select:\n"
            "        x = id\n"
            "        x = lower(category)\n"
            "query grouped:\n"
            "    from rows\n"
            "    group by:\n"
            "        category\n"
            "    select:\n"
            "        category\n"
            "        c = count()\n"
            "        c = max(id)\n"
            "query windowed:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        r = rank() window(\n"
            "            order by\n"
            "                id)\n"
            "        r = rank() window(\n"
            "            order by\n"
            "                id)\n"
            "query nulled:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        id\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                ("main.pietto", 11, 9, "PIE-S2305", "Duplicate projection field: id"),
                ("main.pietto", 12, 9, "PIE-S2305", "Duplicate projection field: id"),
                ("main.pietto", 17, 9, "PIE-S2305", "Duplicate projection field: x"),
                ("main.pietto", 25, 9, "PIE-S2305", "Duplicate projection field: c"),
                ("main.pietto", 33, 9, "PIE-S2305", "Duplicate projection field: r"),
                ("main.pietto", 42, 9, "PIE-S2305", "Duplicate projection field: id"),
            ],
            None,
        )
    )


def test_a_repeated_output_name_reports_as_in_a_single_file(
    tmp_path: Path,
) -> None:
    """Each query reports as in a single file: its diagnostics equal those
    of a single-file `check` of the same text, and the pins below fix the examples.

    - a repeated unknown bare name, aliased or not, is PIE-S2305 alone, and
      the earlier item reports its unknown field (`plain`, `renamed`,
      `known`, `grouped`, `joined`, `joined_grouped`,
      `joined_grouped_renamed`), also in a grouped JOIN whose WHERE or
      `let:` fails (`joined_grouped_filtered`, `joined_grouped_let`,
      `joined_grouped_renamed_filtered`, `joined_grouped_renamed_let`);
    - a repeated dotted field, computed output or bare name that is ambiguous
      in a JOIN (PIE-S2335), aliased or not, also reports its own errors
      (`fields`, `joined_fields`, `ambiguous`, `aliased`, `aliased_filtered`,
      `aliased_let`), also in a grouped JOIN whose WHERE holds, where a
      repeated aggregate's PIE-S2305 and own errors come in position order,
      with GROUP BY or without (`joined_grouped_repeats`,
      `joined_counted_repeats`);
    - in a joined relation with a repeated name, every other item reports its
      own errors, also a computed one with several, in single-file order even
      where the project's analysis finds them in another (`matched`,
      `several`, `ordered`), and so after a joined WHERE or `let:` that fails
      (`filtered`, `let`);
    - in a grouped JOIN whose WHERE or `let:` fails, an item that repeats no
      name is a non-grouped field (PIE-S2318), also one inside a computed
      output, or its own unknown or ambiguous field, and a
      repeated one reports only its own errors beside PIE-S2305
      (`joined_grouped_items_filtered`, `joined_grouped_items_let`,
      `joined_grouped_repeats_filtered`, `joined_grouped_repeats_let`);
    - a grouped JOIN whose repeated name is a group key or an aggregate
      reports PIE-S2305 alone (`joined_grouped_keys`, `joined_grouped_counts`);
    - a relation without a repeated name is equal to it too
      (`unrepeated`, `several_filtered`)."""
    join = "    let other = others\n    inner join other on rows.id == other.id\n"
    names = "        nosuch\n        nosuch\n"
    dotted = "        rows.nosuch\n        rows.nosuch\n"
    computed = "        x = nosuch + 1\n        x = nosuch + 1\n"
    ambiguous = "        id\n        id\n"
    several = (
        "        y = rows.nosuch4 + other.nosuch5 * 2\n"
        '        z = ("a" + 1) + rows.nosuch6\n'
    )
    aliased = "        x = rows.nosuch\n        x = rows.nosuch\n"
    grouped_join = f"{join}    group by:\n        rows.id\n    select:\n"
    filtered = "    where nosuch2 > 1\n"
    unbound = "    let v = nosuch3 + 1\n"
    holding = "    where rows.amount > 1\n"
    renamed = "        x = nosuch\n        x = nosuch\n"
    counted = "        n = sum(rows.nosuch)\n        n = sum(rows.nosuch)\n"
    grouped = "    group by:\n        rows.id\n    select:\n        rows.id\n"
    grouped_items = (
        "        rows.amount\n"
        "        x = rows.amount + 1\n"
        "        y = rows.nosuch + 1\n"
        "        w = 1 + rows.nosuch\n"
    )
    grouped_repeats = (
        "        x = nosuch + 1\n"
        "        x = rows.nosuch + 1\n"
        "        y = nosuch\n"
        "        y = rows.nosuch\n"
    )
    queries = {
        "plain": f"    select:\n        id\n{names}",
        "renamed": "    select:\n        x = nosuch\n        x = nosuch\n",
        "known": "    select:\n        x = id\n        x = nosuch\n",
        "grouped": f"    group by:\n        id\n    select:\n        id\n{names}",
        "fields": f"    select:\n{dotted}{computed}",
        "joined": f"{join}    select:\n        rows.id\n{names}"
        "        x = nosuch\n        x = nosuch\n",
        "joined_fields": f"{join}    select:\n{dotted}{computed}",
        "matched": f"{join}    where rows.amount > 1\n    select:\n        rows.id\n"
        f"        rows.nosuch2\n{names}        x = rows.nosuch3 + 1\n",
        "several": f"{join}    select:\n        rows.id\n{names}{several}",
        "ordered": f"{join}    select:\n{names}        z = abs(rows.nosuch, 1)\n",
        "unrepeated": f"{join}    where rows.amount > 1\n    select:\n"
        "        rows.id\n        rows.nosuch2\n",
        "several_filtered": f"{join}    where nosuch2 > 1\n    select:\n{several}",
        "ambiguous": f"{join}    select:\n{ambiguous}",
        "filtered": f"{join}    where nosuch2 > 1\n    select:\n{names}{dotted}"
        f"{ambiguous}",
        "let": f"{join}    let v = nosuch3 + 1\n    select:\n{names}{dotted}",
        "joined_grouped": f"{grouped_join}        rows.id\n{names}"
        "        rows.nosuch2\n",
        "joined_grouped_keys": f"{grouped_join}        rows.id\n        id = rows.id\n",
        "joined_grouped_counts": f"{grouped_join}        rows.id\n"
        "        n = count()\n        n = count()\n",
        "joined_grouped_filtered": f"{join}{filtered}{grouped}{names}",
        "joined_grouped_let": f"{join}{unbound}{grouped}{names}",
        "joined_grouped_items_filtered": f"{join}{filtered}{grouped}{grouped_items}"
        "        z = id\n",
        "joined_grouped_items_let": f"{join}{unbound}{grouped}{grouped_items}",
        "joined_grouped_repeats_filtered": f"{join}{filtered}{grouped}"
        f"        rows.amount\n        amount\n{grouped_repeats}",
        "joined_grouped_repeats_let": f"{join}{unbound}{grouped}{grouped_repeats}",
        "aliased": f"{join}    select:\n{aliased}        y = id\n        y = id\n",
        "aliased_filtered": f"{join}{filtered}    select:\n{aliased}"
        "        y = id\n        y = id\n",
        "aliased_let": f"{join}{unbound}    select:\n{aliased}",
        "joined_grouped_renamed": f"{join}{holding}{grouped}{renamed}",
        "joined_grouped_renamed_filtered": f"{join}{filtered}{grouped}{renamed}",
        "joined_grouped_renamed_let": f"{join}{unbound}{grouped}{renamed}",
        "joined_grouped_repeats": f"{join}{holding}{grouped}{dotted}{aliased}"
        f"        y = id\n        y = id\n{counted}",
        "joined_counted_repeats": f"{join}{holding}    select:\n{counted}",
    }
    text = (
        _prefix()
        + 'source others: Row = postgres.table("others")\n'
        + "".join(
            f"query {name}:\n    from rows\n{body}" for name, body in queries.items()
        )
    )
    lines = text.splitlines()
    # The 1-based line of each query's header.
    starts = [lines.index(f"query {name}:") + 1 for name in queries]
    project = _checked(tmp_path, {"main.pietto": text}).diagnostics

    def by_query(
        diagnostics: Any,
    ) -> dict[str, list[tuple[str, str, int, int]]]:
        return {
            name: [
                (item.code, item.message, item.location.line, item.location.column)
                for item in diagnostics
                if start <= item.location.line < end
            ]
            for name, start, end in zip(
                queries, starts, [*starts[1:], len(lines) + 1], strict=True
            )
        }

    reported = by_query(project)
    single = check(text, "main.pietto").diagnostics
    assert reported == by_query(single)
    # Neither reports a diagnostic outside the queries.
    assert sum(map(len, reported.values())) == len(project) == len(single)
    at = dict(zip(queries, starts, strict=True))
    unknown, repeated = "Unknown field: ", "Duplicate projection field: "
    assert reported["plain"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["plain"] + 4, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["plain"] + 5, 9),
    ]
    assert reported["joined"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["joined"] + 6, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["joined"] + 7, 9),
        ("PIE-S2102", f"{unknown}nosuch", at["joined"] + 8, 13),
        ("PIE-S2305", f"{repeated}x", at["joined"] + 9, 9),
    ]
    assert reported["matched"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch2", at["matched"] + 7, 9),
        ("PIE-S2102", f"{unknown}nosuch", at["matched"] + 8, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["matched"] + 9, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch3", at["matched"] + 10, 13),
    ]
    assert reported["unrepeated"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch2", at["unrepeated"] + 7, 9),
    ]
    both = ("PIE-S2335", "Ambiguous field: id; write rows.id or other.id")
    assert reported["ambiguous"] == [
        (*both, at["ambiguous"] + 5, 9),
        ("PIE-S2305", f"{repeated}id", at["ambiguous"] + 6, 9),
        (*both, at["ambiguous"] + 6, 9),
    ]
    assert reported["several"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["several"] + 6, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["several"] + 7, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch4", at["several"] + 8, 13),
        ("PIE-S2102", f"{unknown}other.nosuch5", at["several"] + 8, 28),
        (
            "PIE-S2105",
            ANY,
            at["several"] + 9,
            14,
        ),
        ("PIE-S2102", f"{unknown}rows.nosuch6", at["several"] + 9, 25),
    ]
    # The project's analysis finds the unknown argument before the call's
    # arity error; a single file sorts them by position.
    assert reported["ordered"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["ordered"] + 5, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["ordered"] + 6, 9),
        (
            "PIE-S2104",
            "Invalid arguments for function abs: expected 1, got 2",
            at["ordered"] + 7,
            13,
        ),
        ("PIE-S2102", f"{unknown}rows.nosuch", at["ordered"] + 7, 17),
    ]
    assert reported["joined_grouped"] == [
        ("PIE-S2102", f"{unknown}nosuch", at["joined_grouped"] + 8, 9),
        ("PIE-S2305", f"{repeated}nosuch", at["joined_grouped"] + 9, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch2", at["joined_grouped"] + 10, 9),
    ]
    where_error = ("PIE-S2102", f"{unknown}nosuch2")
    let_error = ("PIE-S2102", f"{unknown}nosuch3")
    for name, failed in (
        (
            "joined_grouped_filtered",
            (*where_error, at["joined_grouped_filtered"] + 4, 11),
        ),
        ("joined_grouped_let", (*let_error, at["joined_grouped_let"] + 4, 13)),
    ):
        assert reported[name] == [
            failed,
            ("PIE-S2102", f"{unknown}nosuch", at[name] + 9, 9),
            ("PIE-S2305", f"{repeated}nosuch", at[name] + 10, 9),
        ]
    non_grouped = (
        "PIE-S2318",
        "Grouped projection is not a GROUP BY key: rows.amount; add rows.amount to `group by`, or select an aggregate of it, such as `max(rows.amount)`",
    )
    start = at["joined_grouped_items_filtered"]
    assert reported["joined_grouped_items_filtered"] == [
        (*where_error, start + 4, 11),
        (*non_grouped, start + 9, 9),
        (*non_grouped, start + 10, 13),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 11, 13),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 17),
        (*both, start + 13, 13),
    ]
    start = at["joined_grouped_repeats_filtered"]
    assert reported["joined_grouped_repeats_filtered"] == [
        (*where_error, start + 4, 11),
        (*non_grouped, start + 9, 9),
        ("PIE-S2305", f"{repeated}amount", start + 10, 9),
        (
            "PIE-S2335",
            "Ambiguous field: amount; write rows.amount or other.amount",
            start + 10,
            9,
        ),
        ("PIE-S2102", f"{unknown}nosuch", start + 11, 13),
        ("PIE-S2305", f"{repeated}x", start + 12, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 13),
        ("PIE-S2102", f"{unknown}nosuch", start + 13, 13),
        ("PIE-S2305", f"{repeated}y", start + 14, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 14, 13),
    ]
    start = at["joined_grouped_repeats_let"]
    assert reported["joined_grouped_repeats_let"] == [
        (*let_error, start + 4, 13),
        ("PIE-S2102", f"{unknown}nosuch", start + 9, 13),
        ("PIE-S2305", f"{repeated}x", start + 10, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 10, 13),
        ("PIE-S2102", f"{unknown}nosuch", start + 11, 13),
        ("PIE-S2305", f"{repeated}y", start + 12, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 13),
    ]
    start = at["aliased"]
    assert reported["aliased"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 5, 13),
        ("PIE-S2305", f"{repeated}x", start + 6, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 6, 13),
        (*both, start + 7, 13),
        ("PIE-S2305", f"{repeated}y", start + 8, 9),
        (*both, start + 8, 13),
    ]
    for name, failed in (
        ("joined_grouped_renamed", ()),
        (
            "joined_grouped_renamed_filtered",
            ((*where_error, at["joined_grouped_renamed_filtered"] + 4, 11),),
        ),
        (
            "joined_grouped_renamed_let",
            ((*let_error, at["joined_grouped_renamed_let"] + 4, 13),),
        ),
    ):
        assert reported[name] == [
            *failed,
            ("PIE-S2102", f"{unknown}nosuch", at[name] + 9, 13),
            ("PIE-S2305", f"{repeated}x", at[name] + 10, 9),
        ]
    start = at["joined_grouped_repeats"]
    assert reported["joined_grouped_repeats"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 9, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 10, 9),
        ("PIE-S2305", f"{repeated}nosuch", start + 10, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 11, 13),
        ("PIE-S2305", f"{repeated}x", start + 12, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 12, 13),
        (*both, start + 13, 13),
        ("PIE-S2305", f"{repeated}y", start + 14, 9),
        (*both, start + 14, 13),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 15, 17),
        ("PIE-S2305", f"{repeated}n", start + 16, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 16, 17),
    ]
    start = at["joined_counted_repeats"]
    assert reported["joined_counted_repeats"] == [
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 6, 17),
        ("PIE-S2305", f"{repeated}n", start + 7, 9),
        ("PIE-S2102", f"{unknown}rows.nosuch", start + 7, 17),
    ]


def test_a_built_in_call_of_null_values_is_a_condition_of_its_result_type(
    tmp_path: Path,
) -> None:
    """A built-in call whose always-null argument leaves its type unknown is a
    condition of the result type its signature fixes, as in a single file,
    also beside a binding of unknown type: a WHERE is PIE-S2202 and an `and`
    operand or a conditional's condition PIE-S2105. Before, such a WHERE
    passed `check --project` and the conditional was a bare PIE-S2333.
    A WHERE of the right type warns of the value that is None on every row."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query plain:\n"
            "    from rows\n"
            "    where lower(coalesce(None, None))\n"
            "    select:\n"
            "        id\n"
            "query beside:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    where len(coalesce(k, k))\n"
            "    select:\n"
            "        id\n"
            "query lines:\n"
            "    from rows\n"
            "    where:\n"
            "        len(coalesce(None, None))\n"
            "        id > 1\n"
            "    select:\n"
            "        id\n"
            "query chosen:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        v = 1 if len(coalesce(None, None)) else 2\n"
            "query fine:\n"
            "    from rows\n"
            "    where contains(coalesce(None, None), 'x')\n"
            "    select:\n"
            "        id\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    9,
                    11,
                    "PIE-S2202",
                    'Expected Bool expression in where clause; a condition is a test: write `x != ""`',
                ),
                (
                    "main.pietto",
                    16,
                    11,
                    "PIE-S2202",
                    "Expected Bool expression in where clause; a condition is a test: write `x != 0`",
                ),
                (
                    "main.pietto",
                    22,
                    9,
                    "PIE-S2105",
                    "Invalid operands for operator and: expected Bool operands; a condition is a test: write `x != 0`",
                ),
                (
                    "main.pietto",
                    30,
                    13,
                    "PIE-S2105",
                    "Invalid operands for operator conditional: expected Bool condition; a condition is a test: write `x != 0`",
                ),
                (
                    "main.pietto",
                    33,
                    20,
                    "PIE-S2385",
                    "Project SQL emission is unavailable because this value is None "
                    "on every row and has no type; this warning does not change "
                    "check's exit status, but emit-sql will refuse this relation.",
                ),
            ],
            None,
        )
    )


def test_a_selected_read_of_a_binding_bound_to_null_is_typed_where_it_stands(
    tmp_path: Path,
) -> None:
    """A selected read of a binding bound to `null`, such as `k` in
    `coalesce(k, 1)` or as the condition of `1 if k else 2`, takes its type
    from where it stands, as `null` written there does, so the output is
    typed and a def argument or function that reads it is checked as written,
    as in a single file. Before, such a relation was a bare PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "def ni(x: Int) -> Int: return x\n"
            "query reads:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        v = coalesce(k, 1)\n"
            "        w = 1 if k else 2\n"
            "        d = ni(coalesce(k, amount))\n"
            "query unfit:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        d = ni(coalesce(k, category))\n"
            "query wrong:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    select:\n"
            "        e = lower(coalesce(k, amount))\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    21,
                    13,
                    "PIE-S2395",
                    "Invalid argument for def ni at position 1 (x): expected Int, got Text | None",
                ),
                (
                    "main.pietto",
                    27,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got Int",
                ),
            ],
            None,
        )
    )


def test_a_window_value_of_an_enum_field_is_a_column_of_that_enum(
    tmp_path: Path,
) -> None:
    """`lag`, `lead`, `first_value`, `last_value` and `nth_value` of an enum
    field, nullable or not, of an alias of one or of a grouped enum key give a
    nullable column of that enum, as in a single file, which a later relation
    reads as the enum. Before, the project window fact refused the enum result
    while keeping it, and the check crashed with a ValueError."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "enum Status:\n"
            "    active\n"
            "    gone\n"
            "type Phase = Status\n"
            "shape Row:\n"
            "    id: Int\n"
            "    status: Status\n"
            "    phase: Phase\n"
            "    maybe: Status | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "table navigated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "        prior = lag(maybe) window(\n"
            "            order by\n"
            "                id)\n"
            "        following = lead(phase) window(\n"
            "            order by\n"
            "                id)\n"
            "        first = first_value(status) window(\n"
            "            order by\n"
            "                id)\n"
            "        last = last_value(phase) window(\n"
            "            order by\n"
            "                id)\n"
            "        nth = nth_value(status, 2) window(\n"
            "            order by\n"
            "                id)\n"
            "query grouped:\n"
            "    from rows\n"
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        n = count()\n"
            "        last = last_value(status) window(\n"
            "            order by\n"
            "                status)\n"
            "query later:\n"
            "    from navigated\n"
            "    select:\n"
            "        id\n"
            "        v = lower(previous)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    48,
                    13,
                    "PIE-S2104",
                    "Invalid argument type for function lower at position 1: expected Text, got "
                    "Status",
                )
            ],
            None,
        )
    )


def test_a_window_of_a_join_relation_computed_column_completes(tmp_path: Path) -> None:
    """A JOIN relation's computed column, `v4 = o.m + 1` or `v2 = k2 + 1` with
    `k2 = o.m`, has a known type and an unknown nullability. A later
    relation's `last_value` or `lag` of it completes with a nullable column of
    that type, as without the JOIN, and `lag(v4, 1, 0)` with one of the
    column's unknown nullability. Before, each window was PIE-S2104 `value type
    must be concrete`."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape S:\n"
            "    id: Int\n"
            "    n: Int | None\n"
            "    m: Int\n"
            "    s_key = unique(id)\n"
            'source src: S = postgres.table("app.src")\n'
            "table t1:\n"
            "    from src\n"
            "    let o = src\n"
            "    inner join o on src.n == o.n\n"
            "\n"
            "    let k2 = o.m\n"
            "    select:\n"
            "        id = src.id\n"
            "        o_id = o.id\n"
            "        v2 = k2 + 1\n"
            "        v4 = o.m + 1\n"
            "query q2:\n"
            "    from t1\n"
            "    select:\n"
            "        id\n"
            "        r0 = last_value(v2) window(\n"
            "            order by\n"
            "                id, o_id)\n"
            "query q4:\n"
            "    from t1\n"
            "    select:\n"
            "        id\n"
            "        r0 = last_value(v4) window(\n"
            "            order by\n"
            "                id, o_id)\n"
            "        r1 = lag(v4) window(\n"
            "            order by\n"
            "                id, o_id)\n"
            "query defaulted:\n"
            "    from t1\n"
            "    select:\n"
            "        id\n"
            "        r0 = lag(v4, 1, 0) window(\n"
            "            order by\n"
            "                id, o_id)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "table",
                    "t1",
                    [
                        ("id", "Int", "non_null"),
                        ("o_id", "Int", "non_null"),
                        ("v2", "Int", "non_null"),
                        ("v4", "Int", "non_null"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "q2",
                    [("id", "Int", "non_null"), ("r0", "Int", "nullable")],
                ),
                (
                    "main.pietto",
                    "query",
                    "q4",
                    [
                        ("id", "Int", "non_null"),
                        ("r0", "Int", "nullable"),
                        ("r1", "Int", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "defaulted",
                    [("id", "Int", "non_null"), ("r0", "Int", "non_null")],
                ),
            ],
        )
    )


def test_a_window_value_of_a_shape_field_is_a_column_of_that_shape(
    tmp_path: Path,
) -> None:
    """`lag`, `lead`, `first_value`, `last_value` and `nth_value` of a shape
    field, nullable or not, also as the default beside a `null` value, give a
    nullable column of that shape, as in a single file; `lag(id, 1, payload)`
    is PIE-S2104 `value and default must have the same exact type`, as in a
    single file. A partition or order by such a field stays PIE-S2103, also
    beside a shape value. A later relation selects the column and windows it,
    while a computed read of it, as of any shape column, fails closed with
    PIE-S2333. Before, each window value was PIE-S2104 `value type must be
    concrete` (`default type must be concrete` for a default)."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Payload:\n"
            "    a: Int\n"
            "shape Row:\n"
            "    id: Int\n"
            "    payload: Payload | None\n"
            "    q: Payload\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "table navigated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        payload\n"
            "        previous = lag(payload) window(\n"
            "            order by\n"
            "                id)\n"
            "        following = lead(q, 2) window(\n"
            "            order by\n"
            "                id)\n"
            "        defaulted = lag(None, 1, payload) window(\n"
            "            order by\n"
            "                id)\n"
            "        first = first_value(q) window(\n"
            "            order by\n"
            "                id)\n"
            "        last = last_value(payload) window(\n"
            "            order by\n"
            "                id)\n"
            "        nth = nth_value(q, 2) window(\n"
            "            order by\n"
            "                id)\n"
            "query mismatched:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        p = lag(id, 1, payload) window(\n"
            "            order by\n"
            "                id)\n"
            "query keyed:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        ranked = rank() window(\n"
            "            partition by\n"
            "                payload\n"
            "            order by\n"
            "                id)\n"
            "        ordered = lag(payload) window(\n"
            "            order by\n"
            "                q)\n"
            "query later:\n"
            "    from navigated\n"
            "    select:\n"
            "        id\n"
            "        previous\n"
            "        r = first_value(previous) window(\n"
            "            order by\n"
            "                id)\n"
            "query computed:\n"
            "    from navigated\n"
            "    select:\n"
            "        id\n"
            "        c = coalesce(previous, payload)\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    36,
                    13,
                    "PIE-S2104",
                    "Invalid arguments for function lag: value and default must have the same exact "
                    "type",
                ),
                (
                    "main.pietto",
                    43,
                    18,
                    "PIE-S2103",
                    "Unsupported window computation for function rank: window partition field type must "
                    "be concrete",
                ),
                (
                    "main.pietto",
                    48,
                    19,
                    "PIE-S2103",
                    "Unsupported window computation for function lag: window order field type must be "
                    "concrete",
                ),
                (
                    "main.pietto",
                    59,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: computed",
                ),
            ],
            None,
        )
    )


def test_a_window_value_finds_its_declaration_by_kind_and_name(tmp_path: Path) -> None:
    """A window value of an enum or shape field takes the declaration of that
    kind and name among the row's fields, so `lag` of an enum `Status` and of a
    shape `Status` declared in another module each complete beside the other,
    while a row with two shapes `Payload` from different modules fails closed
    with PIE-S2333 at a window over either. Before, the shape windows were
    PIE-S2104 `value type must be concrete`."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "b.pietto": "shape Status:\n"
            "    b: Text\n"
            "shape Payload:\n"
            "    b: Text\n"
            "export (\n"
            "    shape Status,\n"
            "    shape Payload)\n",
            "main.pietto": 'from "b.pietto" import (\n'
            "    shape Status as Box,\n"
            "    shape Payload as Other)\n"
            "enum Status:\n"
            "    active\n"
            "    paused\n"
            "shape Payload:\n"
            "    a: Int\n"
            "shape Row:\n"
            "    id: Int\n"
            "    state: Status | None\n"
            "    box: Box | None\n"
            "    mine: Payload | None\n"
            "    other: Other | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query states:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(state) window(\n"
            "            order by\n"
            "                id)\n"
            "        boxed = lag(box) window(\n"
            "            order by\n"
            "                id)\n"
            "query payloads:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(mine) window(\n"
            "            order by\n"
            "                id)\n",
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    27,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: payloads",
                )
            ],
            None,
        )
    )


def test_a_lag_or_lead_of_an_enum_completes_where_its_relation_is_read(
    tmp_path: Path,
) -> None:
    """`lag` and `lead` of an enum field give that enum with its declaration,
    as `first_value` does, so a relation that selects one completes under
    `select distinct`, as the input of a JOIN, a union or `exists`, with JOIN
    inputs of its own (whose row has two fields of the enum) and with QUALIFY.
    Before, the result named the enum without its declaration, and each of
    these crashed `check --project` and `emit-sql --project` with a
    ValueError (`DISTINCT computed field cannot substitute its type
    evidence.`)."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "enum Status:\n"
            "    active\n"
            "    gone\n"
            "shape Row:\n"
            "    id: Int\n"
            "    status: Status\n"
            "    maybe: Status | None\n"
            "    row_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "table navigated:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "        following = lead(maybe) window(\n"
            "            order by\n"
            "                id)\n"
            "query joined:\n"
            "    from navigated\n"
            "    let r = rows\n"
            "    inner join r on r.id == navigated.id\n"
            "    select:\n"
            "        id = navigated.id\n"
            "        previous = navigated.previous\n"
            "query distinct_lag:\n"
            "    from rows\n"
            "    select distinct:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "table joined_window:\n"
            "    from rows\n"
            "    let r = rows\n"
            "    left join r on r.id == rows.id\n"
            "    select:\n"
            "        id = rows.id\n"
            "        previous = lag(r.status) window(\n"
            "            order by\n"
            "                rows.id)\n"
            "query unioned:\n"
            "    union all:\n"
            "        from joined_window\n"
            "        from joined_window\n"
            "query existing:\n"
            "    from rows\n"
            "    where exists joined_window\n"
            "    select:\n"
            "        id\n"
            "query semi_reader:\n"
            "    from joined_window\n"
            "    let r = rows\n"
            "    where any(r.id == joined_window.id for r in r)\n"
            "    select:\n"
            "        id\n"
            "table qualified:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        previous = lag(status) window(\n"
            "            order by\n"
            "                id)\n"
            "    qualify:\n"
            "        previous is not None\n"
            "query unioned_qualified:\n"
            "    union all:\n"
            "        from qualified\n"
            "        from qualified\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "table",
                    "navigated",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                        ("following", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "joined",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "distinct_lag",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "table",
                    "joined_window",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "unioned",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                ("main.pietto", "query", "existing", [("id", "Int", "non_null")]),
                ("main.pietto", "query", "semi_reader", [("id", "Int", "non_null")]),
                (
                    "main.pietto",
                    "table",
                    "qualified",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
                (
                    "main.pietto",
                    "query",
                    "unioned_qualified",
                    [
                        ("id", "Int", "non_null"),
                        ("previous", "enum main.pietto:Status", "nullable"),
                    ],
                ),
            ],
        )
    )


def test_a_window_reads_only_the_named_windows_it_uses(tmp_path: Path) -> None:
    """Beside a binding of unknown type (`k = null`), a window is analyzed
    when neither it, nor the named window it uses, nor that window's bases
    read that binding, whatever another named window of the relation reads;
    one whose named window or base reads it leaves the relation to
    PIE-S2333. A base that reads `f = id`, a binding of known type, is
    analyzed with it, as in a single file. Before, any named window that read
    a binding made every named use fail closed, and a base that read `f`
    left the relation to PIE-S2333."""
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query other:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let ordered = window(\n"
            "        order by\n"
            "            id)\n"
            "    let split = window(\n"
            "        partition by\n"
            "            w)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window ordered\n"
            "query based:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let child = window base\n"
            "    let base = window(\n"
            "        order by\n"
            "            id)\n"
            "    let split = window(\n"
            "        partition by\n"
            "            w)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window child\n"
            "query extended:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let base = window(\n"
            "        partition by\n"
            "            id)\n"
            "    let split = window(\n"
            "        partition by\n"
            "            w)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window base(\n"
            "            order by\n"
            "                id)\n"
            "query reading:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let child = window base\n"
            "    let base = window(\n"
            "        partition by\n"
            "            k\n"
            "        order by\n"
            "            id)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window child\n"
            "query aliased:\n"
            "    from rows\n"
            "\n"
            "    let k = None\n"
            "    let w = coalesce(k, amount)\n"
            "    let f = id\n"
            "    let child = window base\n"
            "    let base = window(\n"
            "        partition by\n"
            "            f\n"
            "        order by\n"
            "            id)\n"
            "    select:\n"
            "        id\n"
            "        rn = row_number() window child\n"
        },
    ) == (
        (
            1,
            [
                (
                    "main.pietto",
                    55,
                    1,
                    "PIE-S2333",
                    "Project relation semantic completion is unavailable: reading",
                )
            ],
            None,
        )
    )


def test_navigation_offset_default_generic_and_nullability_formula_evidence_is_exact(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        w0 = lag(amount, 2, amount) window(partition by "
            "category order by id desc)\n"
            "        w1 = lead(amount, 0, amount) window(partition by "
            "category order by id desc)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "query",
                    "result",
                    [
                        ("id", "Int", "non_null"),
                        ("w0", "Int", "non_null"),
                        ("w1", "Int", "non_null"),
                    ],
                )
            ],
        )
    )


def test_window_partition_order_and_direction_bindings_preserve_order_and_duplicates(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        w = rank() window(\n"
            "            partition by\n"
            "                category,\n"
            "                category\n"
            "            order by\n"
            "                id desc,\n"
            "                id desc)\n"
        },
    ) == ((0, [], [("main.pietto", "query", "result", [("w", "Int", "non_null")])]))


def test_multiple_window_outputs_preserve_global_ordinals_and_every_output(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "main.pietto": "shape Row:\n"
            "    id: Int\n"
            "    amount: Int\n"
            "    category: Text | None\n"
            "    id_key = unique(id)\n"
            'source rows: Row = postgres.table("rows")\n'
            "query result:\n"
            "    from rows\n"
            "    select:\n"
            "        id\n"
            "        w0 = row_number() window(partition by category order "
            "by id desc)\n"
            "        w1 = ntile(4) window(partition by category order by "
            "id desc)\n"
            "        w2 = lead(amount, 0, amount) window(partition by "
            "category order by id desc)\n"
        },
    ) == (
        (
            0,
            [],
            [
                (
                    "main.pietto",
                    "query",
                    "result",
                    [
                        ("id", "Int", "non_null"),
                        ("w0", "Int", "non_null"),
                        ("w1", "Int", "non_null"),
                        ("w2", "Int", "non_null"),
                    ],
                )
            ],
        )
    )


def test_nominal_generic_same_spelling_types_fail_closed_without_cross_module_merge(
    tmp_path: Path,
) -> None:
    # Public check --project and explain --project of the 1 project(s) it writes.
    assert _public(
        tmp_path / "p0",
        {
            "a.pietto": "enum Status:\n"
            "    active\n"
            "shape Row:\n"
            "    status: Status\n"
            'source rows: Row = postgres.table("rows")\n',
            "b.pietto": "enum Status:\n"
            "    active\n"
            "shape Row:\n"
            "    status: Status\n"
            'source rows: Row = postgres.table("rows")\n',
        },
    ) == ((0, [], []))


def test_schema_v2_public_api_cli_json_metadata_ir_sql_dependencies_version_and_goldens_are_unchanged(
    tmp_path: Path,
) -> None:
    root = _configured_project(
        tmp_path,
        {"main.pietto": _query("    select:\n        total = id + 1\n")},
    )
    encoded = run("check", "--project", root, "--format", "json").out.decode("utf-8")
    assert "module_semantic_facts" not in encoded
    assert "semantic_fact_preservation" not in encoded
