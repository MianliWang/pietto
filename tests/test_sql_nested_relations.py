"""Emission of nested relations.

A checked Collect read or Unnest is refused per target where the target does
not admit it: PostgreSQL emits a Collect read of the selected table or query
(D-S08-4), every other Collect read, every Unnest and every MySQL read keep
PIE-B1003. Each Collect column below the refusals is first attached to a real
flat PostgreSQL emission by ``_pietto_sql_nested_collect``: the target, terminal
and capture scope are the ones the flat block read realizes. The real nested
programs after them go through their own verified plans. Every expected
statement is written out.
"""

from __future__ import annotations

import json
from pathlib import Path
import re
import sys

import pytest

import _pietto_execution_nested_oracle as oracle
import _pietto_sql_emission_public as emission_public
import _pietto_sql_nested_collect as collecting
from _pietto_plan_nested import (
    HEAD,
    LISTED,
    LISTED_KEPT,
    LISTED_PLACES,
    SHAPES,
    UNNEST_PARENT,
    UNNEST_SHAPES,
    emission_contract,
    keyed_sources,
    imported_sources,
    imported_unnest_sources,
    retained_unnest_sources,
    retained_unnest_contract,
    retained_outer_sources,
    project,
    sources,
)
import pietto.execution as execution
from pietto.cli import main as cli_main

pytestmark = pytest.mark.ci_workload("general-runtime")

# Each shape's Collect reads, where `collect` is written, in source order.
READS = {
    "closed": [("main.pietto", 22, 18)],
    "top_k": [("main.pietto", 26, 25)],
    "joined_capture": [("main.pietto", 27, 26)],
    "joined_parent": [("main.pietto", 23, 18)],
    "parallel": [("main.pietto", 25, 14), ("main.pietto", 26, 14)],
    "ordered_parent": [("main.pietto", 21, 18)],
    "windowed": [("main.pietto", 24, 18)],
    "staged_capture": [("main.pietto", 26, 25)],
    "distinct_producer": [("main.pietto", 22, 18)],
    "qualify_producer": [("main.pietto", 25, 18)],
    "reader": [("main.pietto", 21, 18)],
    "exists_reader": [("main.pietto", 21, 18)],
    "scalar_reader": [("main.pietto", 21, 18)],
    "imported": [("parent.pietto", 21, 18)],
}
SENTINELS = ("nested_relation", "<nested relation>")


def _project(tmp_path, shape, dialect):
    target = "postgres" if dialect == "postgres" else "mysql"
    files = (
        imported_sources(target)
        if shape == "imported"
        else imported_unnest_sources(target)
        if shape == "unnest_imported"
        else sources(shape, target)
    )
    root = project(tmp_path / f"{shape}-{dialect}", files)
    module = "parent.pietto" if shape.endswith("imported") else "main.pietto"
    contract = json.loads(emission_contract(target, module))
    if shape in ("unnest_language", "unnest_inner_nullable"):
        source_name = "orders" if shape == "unnest_language" else "rows"
        contract["sources"] = [
            item
            for item in contract["sources"]
            if item["selector"]["name"] == source_name
        ]
    if shape in ("reader", "exists_reader", "scalar_reader", "imported"):
        contract["sources"] = [
            source
            for source in contract["sources"]
            if source["selector"]["name"] == "rows"
        ]
    if shape.startswith("unnest") or shape in (
        "reader",
        "exists_reader",
        "scalar_reader",
        "imported",
    ):
        contract["environment"].append(
            {
                "key": "identifier_case",
                "scope": "statement",
                "value": "quoted_exact"
                if target == "postgres"
                else "lower_case_table_names=0",
            }
        )
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return root


def _emit(root, dialect, capsys, *extra, kind="query"):
    code = cli_main(
        [
            "emit-sql",
            "--project",
            str(root),
            "--module",
            "main.pietto",
            "--kind",
            kind,
            "--name",
            "result",
            "--dialect",
            dialect,
            "--emission-contract",
            "contract.json",
            *extra,
        ]
    )
    captured = capsys.readouterr()
    return code, captured.out, captured.err


POSTGRES_READERS = ("reader", "exists_reader", "scalar_reader", "imported")


@pytest.mark.parametrize(
    ("shape", "dialect"),
    (*((shape, "mysql") for shape in (*SHAPES, "imported")),),
)
def test_a_checked_collect_program_is_blocked_at_each_read(
    tmp_path, capsys, shape, dialect, monkeypatch
):
    root = _project(tmp_path, shape, dialect)
    monkeypatch.chdir(root)
    assert cli_main(["check", "--project", ".", "--format", "json"]) == 0
    checked = json.loads(capsys.readouterr().out)
    assert checked["ok"] is True and checked["diagnostics"] == []

    code, out, _ = _emit(root, dialect, capsys, "--format", "json")
    document = json.loads(out)
    assert code == 1
    assert document["status"] == "BLOCKED"
    assert document["artifact"] is None
    assert document["cli_errors"] == [] and document["diagnostics"] == []
    assert [
        (
            item["code"],
            item["subject"]["detail"],
            item["subject"]["reference"],
            (
                item["location"]["path"],
                item["location"]["line"],
                item["location"]["column"],
            ),
        )
        for item in document["blockers"]
    ] == [
        (
            "PIE-B1003",
            "collect_not_admitted",
            {"kind": "collect", "position": position},
            location,
        )
        for position, location in enumerate(READS[shape])
    ]
    assert not any(sentinel in out for sentinel in SENTINELS)

    code, out, text = _emit(root, dialect, capsys, "--format", "text")
    assert code == 1 and out == ""
    assert text.splitlines()[0] == "pietto.sql-emission.v1 BLOCKED"
    assert [line for line in text.splitlines() if line.startswith("blocker")] == [
        "blocker PIE-B1003 UNSUPPORTED_RULE: collect_not_admitted "
        f"({path}:{line}:{column})"
        for path, line, column in READS[shape]
    ]
    assert not any(sentinel in text for sentinel in SENTINELS)


@pytest.mark.parametrize("shape", POSTGRES_READERS)
def test_named_collect_reader_has_one_public_verified_document(tmp_path, capsys, shape):
    root = _project(tmp_path, shape, "postgres")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    assert code == 0
    document = json.loads(out)
    assert document["status"] == "VERIFIED"
    assert emission_public.decode_public(out.encode()) == document
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission == out.encode()


@pytest.mark.parametrize(
    "retained, filtered", (("sibling", False), ("nested", False), ("sibling", True))
)
def test_retained_group_cli_compiled_and_strict_reader_agree(
    tmp_path, capsys, retained, filtered
):
    files = retained_unnest_sources()
    files["main.pietto"] = files["main.pietto"].replace(
        "retained = p.sibling", f"retained = p.{retained}"
    )
    if filtered:
        files["main.pietto"] = files["main.pietto"].replace(
            "    select:\n", "    where child.id > 0\n    select:\n"
        )
    root = project(tmp_path / "retained", files)
    (root / "contract.json").write_text(
        json.dumps(retained_unnest_contract()), encoding="utf-8"
    )
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    assert code == 0
    document = json.loads(out)
    assert document["status"] == "VERIFIED"
    assert emission_public.decode_public(out.encode()) == document
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission == out.encode()


def test_outer_join_public_collection_keeps_container_nullability(tmp_path, capsys):
    root = project(tmp_path / "outer", retained_outer_sources())
    (root / "contract.json").write_text(
        json.dumps(retained_unnest_contract()), encoding="utf-8"
    )
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    assert code == 0, out
    document = json.loads(out)
    assert document["columns"][-1]["nullable"] is True
    assert document["columns"][-1]["logical_type"]["element"][0]["nullable"] is False
    assert emission_public.decode_public(out.encode()) == document
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission == out.encode()


# `len`, `sum` and `any` of a row's collected list (S06): PostgreSQL reads the
# Collect carrier of the input row (its count column, then one array per child
# field). A NULL count is a missing container; `sum` and `any` read the arrays'
# element rows in one scalar subquery each.
LISTED_SQL_SELECT = (
    'WITH "p0" AS (SELECT "s0"."id" AS "c0", "s0"."total" AS '
    '"c1", "s0"."id" AS "c2" FROM "public"."orders" AS "s0"), "p1" AS '
    '(SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", ROW_NUMBER() OVER '
    '(ORDER BY "t0"."c2" ASC) AS "c2" FROM "p0" AS "t0" ORDER BY "t0"."c2" ASC), '
    '"p2" AS (SELECT "s1"."id" AS "c0", "g0"."n" AS '
    '"c1", "g0"."a0" AS "c1_0", "g0"."a1" AS "c1_1" FROM "public"."rows" AS "s1" '
    'LEFT JOIN LATERAL (SELECT COUNT(*) AS "n", ARRAY_AGG("e0"."c0" ORDER BY '
    '"e0"."c2") AS "a0", ARRAY_AGG("e0"."c1" ORDER BY "e0"."c2") AS "a1" FROM "p1" '
    'AS "e0") AS "g0" ON TRUE) SELECT "s2"."c0" AS "id", "s2"."c1" AS "n", CASE '
    'WHEN "s2"."c1" IS NULL THEN NULL ELSE COALESCE((SELECT CAST(SUM(CAST("l"."c1" '
    "AS pg_catalog.int8)) AS pg_catalog.int8) FROM ROWS FROM "
    '(pg_catalog.unnest("s2"."c1_0"), pg_catalog.unnest("s2"."c1_1")) AS "l" '
    '("c0", "c1") WHERE ("l"."c1" > CAST(1 AS pg_catalog.int8))), 0) END AS '
    '"total", CASE WHEN "s2"."c1" IS NULL THEN NULL ELSE EXISTS (SELECT 1 FROM '
    'ROWS FROM (pg_catalog.unnest("s2"."c1_0"), pg_catalog.unnest("s2"."c1_1")) AS '
    '"l" ("c0", "c1") WHERE ("l"."c1" > CAST(10 AS pg_catalog.int8))) END AS '
    '"big", CASE WHEN "s2"."c1" IS NULL THEN NULL ELSE COALESCE((SELECT '
    "CAST(SUM(CAST(CAST(1 AS pg_catalog.int8) AS pg_catalog.int8)) AS "
    'pg_catalog.int8) FROM ROWS FROM (pg_catalog.unnest("s2"."c1_0"), '
    'pg_catalog.unnest("s2"."c1_1")) AS "l" ("c0", "c1") WHERE ("l"."c0" > CAST(2 '
    'AS pg_catalog.int8))), 0) END AS "c", CASE WHEN "s2"."c1" IS NULL THEN NULL '
    'ELSE COALESCE((SELECT CAST(SUM(CAST("l"."c1" AS pg_catalog.int8)) AS '
    'pg_catalog.int8) FROM ROWS FROM (pg_catalog.unnest("s2"."c1_0"), '
    'pg_catalog.unnest("s2"."c1_1")) AS "l" ("c0", "c1")), 0) END AS "plain" FROM '
    '"p2" AS "s2"'
)
LISTED_SQL_KEPT = (
    'WITH "p0" AS (SELECT "s0"."id" AS "c0", "s0"."total" AS '
    '"c1", "s0"."id" AS "c2" FROM "public"."orders" AS "s0"), "p1" AS '
    '(SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", ROW_NUMBER() OVER '
    '(ORDER BY "t0"."c2" ASC) AS "c2" FROM "p0" AS "t0" ORDER BY "t0"."c2" ASC), '
    '"p2" AS (SELECT "s1"."id" AS "c0", "g0"."n" AS '
    '"c1", "g0"."a0" AS "c1_0", "g0"."a1" AS "c1_1" FROM "public"."rows" AS "s1" '
    'LEFT JOIN LATERAL (SELECT COUNT(*) AS "n", ARRAY_AGG("e0"."c0" ORDER BY '
    '"e0"."c2") AS "a0", ARRAY_AGG("e0"."c1" ORDER BY "e0"."c2") AS "a1" FROM "p1" '
    'AS "e0") AS "g0" ON TRUE), "p3" AS '
    '(SELECT "m0"."id" AS "c0", "m1"."c1" '
    'AS "c3", "m1"."c1_0" AS "c3_0", "m1"."c1_1" AS "c3_1" FROM "public"."rows" AS '
    '"m0" LEFT JOIN "p2" AS "m1" ON ("m0"."id" = "m1"."c0")), "p4" AS '
    '(SELECT "t0"."c0" AS "c0", "t0"."c3" AS "c1", "t0"."c3_0" '
    'AS "c1_0", "t0"."c3_1" AS "c1_1" FROM "p3" AS "t0") SELECT "s4"."c0" AS "id", '
    '"s4"."c1" AS "n", CASE WHEN "s4"."c1" IS NULL THEN NULL ELSE COALESCE((SELECT '
    'CAST(SUM(CAST("l"."c1" AS pg_catalog.int8)) AS pg_catalog.int8) FROM ROWS '
    'FROM (pg_catalog.unnest("s4"."c1_0"), pg_catalog.unnest("s4"."c1_1")) AS "l" '
    '("c0", "c1") WHERE ("l"."c0" > CAST(1 AS pg_catalog.int8))), 0) END AS '
    '"total", CASE WHEN "s4"."c1" IS NULL THEN NULL ELSE EXISTS (SELECT 1 FROM '
    'ROWS FROM (pg_catalog.unnest("s4"."c1_0"), pg_catalog.unnest("s4"."c1_1")) AS '
    '"l" ("c0", "c1") WHERE ("l"."c1" > CAST(10 AS pg_catalog.int8))) END AS "big" '
    'FROM "p4" AS "s4"'
)
LISTED_SQL_WHERE = (
    'WITH "p0" AS (SELECT "s0"."id" AS "c0", "s0"."total" AS '
    '"c1", "s0"."id" AS "c2" FROM "public"."orders" AS "s0"), "p1" AS '
    '(SELECT "t0"."c0" AS "c0", "t0"."c1" AS "c1", ROW_NUMBER() OVER '
    '(ORDER BY "t0"."c2" ASC) AS "c2" FROM "p0" AS "t0" ORDER BY "t0"."c2" ASC), '
    '"p2" AS (SELECT "s1"."id" AS "c0", "g0"."n" AS '
    '"c1", "g0"."a0" AS "c1_0", "g0"."a1" AS "c1_1" FROM "public"."rows" AS "s1" '
    'LEFT JOIN LATERAL (SELECT COUNT(*) AS "n", ARRAY_AGG("e0"."c0" ORDER BY '
    '"e0"."c2") AS "a0", ARRAY_AGG("e0"."c1" ORDER BY "e0"."c2") AS "a1" FROM "p1" '
    'AS "e0") AS "g0" ON TRUE), "p3" AS (SELECT '
    '"s2"."c0" AS "c0", "s2"."c1" AS "c1", "s2"."c1_0" AS "c1_0", "s2"."c1_1" AS '
    '"c1_1", CASE WHEN "s2"."c1" IS NULL THEN NULL ELSE COALESCE((SELECT '
    "CAST(SUM(CAST(CAST(1 AS pg_catalog.int8) AS pg_catalog.int8)) AS "
    'pg_catalog.int8) FROM ROWS FROM (pg_catalog.unnest("s2"."c1_0"), '
    'pg_catalog.unnest("s2"."c1_1")) AS "l" ("c0", "c1") WHERE ("l"."c1" > CAST(3 '
    'AS pg_catalog.int8))), 0) END AS "c2" FROM "p2" AS "s2"), "p4" AS '
    '(SELECT "t3"."c0" AS "c0", "t3"."c2" AS "c2" FROM "p3" AS '
    '"t3" WHERE (CASE WHEN "t3"."c1" IS NULL THEN NULL ELSE EXISTS (SELECT 1 FROM '
    'ROWS FROM (pg_catalog.unnest("t3"."c1_0"), pg_catalog.unnest("t3"."c1_1")) AS '
    '"l" ("c0", "c1") WHERE ("l"."c1" > CAST(10 AS pg_catalog.int8))) END AND '
    '("t3"."c1" > CAST(1 AS pg_catalog.int8)))) SELECT "t4"."c0" AS "id", '
    '"t4"."c2" AS "k" FROM "p4" AS "t4"'
)


def _listed_root(directory, body, target):
    root = project(directory, {"main.pietto": HEAD.format(target=target) + body})
    contract = json.loads(emission_contract(target))
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if target == "postgres"
            else "lower_case_table_names=0",
        }
    )
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    return root


@pytest.mark.parametrize(
    ("body", "expected"),
    (
        (LISTED, LISTED_SQL_SELECT),
        (LISTED_KEPT, LISTED_SQL_KEPT),
        (LISTED_PLACES, LISTED_SQL_WHERE),
    ),
    ids=("select", "left-join-carrier", "let-where"),
)
def test_a_list_operation_reads_its_rows_collect_carrier(
    tmp_path, capsys, body, expected
):
    root = _listed_root(tmp_path / "pg", body, "postgres")
    assert cli_main(["check", "--project", str(root)]) == 0
    capsys.readouterr()

    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    document = json.loads(out)

    assert (code, document["status"], document["sql"]) == (0, "VERIFIED", expected)
    compiled = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert compiled.emission == out.encode()


def test_mysql_refuses_the_collect_that_a_list_operation_reads(tmp_path, capsys):
    root = _listed_root(tmp_path / "my", LISTED, "mysql")

    code, out, _ = _emit(root, "mysql", capsys, "--format", "json")
    document = json.loads(out)

    assert (code, document["status"], document["artifact"]) == (1, "BLOCKED", None)
    assert [
        (
            item["code"],
            item["subject"]["detail"],
            (item["location"]["line"], item["location"]["column"]),
        )
        for item in document["blockers"]
    ] == [("PIE-B1003", "collect_not_admitted", (23, 18))]
    with pytest.raises(execution.CompileRejected) as error:
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="result",
            dialect="mysql",
            emission_contract="contract.json",
        )
    assert json.loads(error.value.emission) == document


def test_compile_query_refuses_a_collect_program_with_the_command_document(
    tmp_path, capsys
):
    dialect = "mysql"
    root = _project(tmp_path, "top_k", dialect)
    _, out, _ = _emit(root, dialect, capsys, "--format", "json")

    with pytest.raises(execution.CompileRejected) as error:
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
    assert error.value.status == "BLOCKED"
    assert json.loads(error.value.emission) == json.loads(out)


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_table_function_refusal_precedes_the_collect_refusal(
    tmp_path, capsys, dialect
):
    target = "postgres" if dialect == "postgres" else "mysql"
    files = sources("closed", target)
    files["main.pietto"] = files["main.pietto"].replace(
        "    from rows\n    select:\n        id\n        nested",
        "    from rows\n    where exists series\n    select:\n        id\n        nested",
    ) + (
        "query series:\n    from generate_series(1, 3, 1) as n\n    select:\n        n\n"
    )
    root = project(tmp_path / dialect, files)
    (root / "contract.json").write_text(collecting.contract(target), encoding="utf-8")

    _, out, _ = _emit(root, dialect, capsys, "--format", "json")
    document = json.loads(out)
    if dialect == "postgres":
        # Both reads are admitted: the series in its CTE, the Collect lateral.
        assert document["status"] == "VERIFIED"
        assert document["sql"].count(" LEFT JOIN LATERAL (") == 1
        return
    details = [item["subject"]["detail"] for item in document["blockers"]]
    assert details == [
        "table_function_not_admitted",
        "collect_not_admitted",
    ]


_COLLECT = ("collect_not_admitted", "collect", "main.pietto", 23, 18)
# Each Unnest shape's refusals, in source order: the parent's Collect read,
# then each Unnest let.
REFUSALS = {
    **{
        shape: [
            _COLLECT,
            ("unnest_not_admitted", "unnest", "main.pietto", line, 5),
        ]
        for shape, line in (
            ("unnest_cross", 26),
            ("unnest_inner", 26),
            ("unnest_left", 26),
            ("unnest_left_where", 26),
            ("unnest_left_on_parent", 26),
            ("unnest_left_on_match", 26),
            ("unnest_ordered", 26),
            ("unnest_alias", 27),
            ("unnest_left_joined_parent", 28),
            ("unnest_join_binding", 28),
            ("unnest_cross_joined_parent", 28),
            ("unnest_beside_series", 27),
            ("unnest_captured_exists", 32),
        )
    },
    "unnest_two_bodies": [
        _COLLECT,
        ("unnest_not_admitted", "unnest", "main.pietto", 26, 5),
        ("unnest_not_admitted", "unnest", "main.pietto", 32, 5),
    ],
    "unnest_imported": [
        ("unnest_not_admitted", "unnest", "main.pietto", 6, 5),
        ("collect_not_admitted", "collect", "parent.pietto", 23, 18),
    ],
    "unnest_language": [
        ("collect_not_admitted", "collect", "main.pietto", 22, 25),
        ("unnest_not_admitted", "unnest", "main.pietto", 25, 5),
    ],
    "unnest_inner_nullable": [
        ("collect_not_admitted", "collect", "main.pietto", 21, 18),
        ("unnest_not_admitted", "unnest", "main.pietto", 24, 5),
    ],
}


POSTGRES_UNNEST_ADMITTED = tuple(
    shape for shape in REFUSALS if shape != "unnest_two_bodies"
)


@pytest.mark.parametrize(
    ("shape", "dialect"),
    tuple((shape, "mysql") for shape in REFUSALS)
    + tuple(
        (shape, "postgres")
        for shape in REFUSALS
        if shape not in POSTGRES_UNNEST_ADMITTED
    ),
)
def test_a_checked_unnest_program_is_blocked_at_each_let(
    tmp_path, capsys, shape, dialect, monkeypatch
):
    assert set(REFUSALS) == {*UNNEST_SHAPES, "unnest_imported"}
    root = _project(tmp_path, shape, dialect)
    monkeypatch.chdir(root)
    assert cli_main(["check", "--project", ".", "--format", "json"]) == 0
    checked = json.loads(capsys.readouterr().out)
    # A WHERE that asks for a match of the left join is a warning.
    warned = ["PIE-S2383"] if shape == "unnest_left_where" else []
    assert checked["ok"] is True
    assert [item["code"] for item in checked["diagnostics"]] == warned

    code, out, _ = _emit(root, dialect, capsys, "--format", "json")
    document = json.loads(out)
    assert code == 1
    assert (document["status"], document["artifact"]) == ("BLOCKED", None)
    assert document["cli_errors"] == []
    assert [item["code"] for item in document["diagnostics"]] == warned
    expected = [
        item
        for item in REFUSALS[shape]
        if dialect != "postgres" or item[1] != "collect"
    ]
    if shape == "unnest_beside_series" and dialect == "mysql":
        # The table-function refusal precedes every nested one (D70.05).
        assert document["blockers"][0]["subject"]["detail"] == (
            "table_function_not_admitted"
        )
        document["blockers"] = document["blockers"][1:]
    # Each kind's references count in source order within a module.
    counts = {"collect": 0, "unnest": 0}
    references = []
    for _, kind, _, _, _ in expected:
        references.append({"kind": kind, "position": counts[kind]})
        counts[kind] += 1
    assert [
        (
            item["code"],
            item["subject"]["detail"],
            item["subject"]["reference"],
            (
                item["location"]["path"],
                item["location"]["line"],
                item["location"]["column"],
            ),
        )
        for item in document["blockers"]
    ] == [
        ("PIE-B1003", detail, reference, (path, line, column))
        for (detail, _, path, line, column), reference in zip(
            expected, references, strict=True
        )
    ]
    assert not any(sentinel in out for sentinel in SENTINELS)

    code, out, text = _emit(root, dialect, capsys, "--format", "text")
    assert code == 1 and out == ""
    assert text.splitlines()[0] == "pietto.sql-emission.v1 BLOCKED"
    assert [
        line
        for line in text.splitlines()
        if line.startswith("blocker") and "table_function" not in line
    ] == [
        f"blocker PIE-B1003 UNSUPPORTED_RULE: {detail} ({path}:{line}:{column})"
        for detail, _, path, line, column in expected
    ]
    assert not any(sentinel in text for sentinel in SENTINELS)


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_compile_query_refuses_an_unnest_program_with_the_command_document(
    tmp_path, capsys, dialect
):
    root = _project(tmp_path, "unnest_two_bodies", dialect)
    _, out, _ = _emit(root, dialect, capsys, "--format", "json")

    with pytest.raises(execution.CompileRejected) as error:
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
    assert error.value.status == "BLOCKED"
    assert json.loads(error.value.emission) == json.loads(out)
    assert "unnest_not_admitted" in out


@pytest.mark.parametrize(
    "shape",
    (
        *POSTGRES_UNNEST_ADMITTED,
        "parent_order_limit",
        "reader_first",
        "table_unnests",
    ),
)
def test_a_direct_unnest_cli_and_public_compile_share_the_verified_artifact(
    tmp_path, capsys, shape
):
    written = shape in POSTGRES_UNNEST_ADMITTED
    root = _project(tmp_path, shape if written else "unnest_cross", "postgres")
    if shape == "reader_first":
        # The reader's two relation uses, the Unnest among them, come first in the plan.
        path = root / "main.pietto"
        head, rest = path.read_text().split("query parent:\n")
        parent, reader = rest.split("query result:\n")
        path.write_text(f"{head}query result:\n{reader}\nquery parent:\n{parent}")
    if shape == "table_unnests":
        # A named table expands the field, and the selected query reads that table.
        path = root / "main.pietto"
        text = path.read_text().replace("query result:\n", "table expanded:\n")
        path.write_text(
            text + "query result:\n    from expanded\n    select:\n        id\n"
        )
    if shape == "parent_order_limit":
        path = root / "main.pietto"
        path.write_text(
            path.read_text().replace(
                "query result:\n", "    order by id\n    limit 3\nquery result:\n", 1
            )
        )
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    assert code == 0
    document = json.loads(out)
    assert document["status"] == "VERIFIED"
    assert "JOIN LATERAL ROWS FROM" in document["sql"]
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission == out.encode()
    assert emission_public.decode_public(out.encode()) == document


_TWO_LISTS = """query pair:
    let first:
        from orders
        select:
            id
        order by id
    let second:
        capture rows
        from orders
        where orders.customer_id == rows.id
        select:
            total
        order by orders.id
    from rows
    select:
        id
        firsts = collect first
        seconds = collect second
"""
_HELD = """table held:
    from rows
    inner join parent on parent.id == rows.id
    select:
        id = rows.id
        kept = parent.nested
        again = parent.nested
"""


def _unnested(relation, field, column="total", *, kind="query", before=""):
    return (
        f"{kind} result:\n    from {relation}\n{before}"
        f"    let o = unnest({relation}.{field})\n    cross join o\n"
        f"    select:\n        id = {relation}.id\n        v = o.{column}\n"
    )


_HANDED_ON = {
    # A program, its relation `result`, and the child array that its UNNEST reads.
    "by one name": (UNNEST_PARENT + _HELD + _unnested("held", "kept"), "c1_1"),
    "by another name": (UNNEST_PARENT + _HELD + _unnested("held", "again"), "c2_1"),
    "twice": (
        UNNEST_PARENT
        + _HELD
        + "query third:\n    from rows\n    left join held on held.id == rows.id\n"
        + "    select:\n        id = rows.id\n        last = held.again\n"
        + _unnested("third", "last"),
        "c1_1",
    ),
    # A table's Unnest: compile_query refused what emit-sql verified.
    "by a table": (UNNEST_PARENT + _unnested("parent", "nested", kind="table"), "c1_1"),
    # Two collections of one relation behind another JOIN; `result` reads one of them.
    "beside the first": (
        _TWO_LISTS
        + _unnested(
            "pair", "seconds", before="    inner join rows on rows.id == pair.id\n"
        ),
        "c2_0",
    ),
    "beside the second": (
        _TWO_LISTS
        + _unnested(
            "pair", "firsts", "id", before="    inner join rows on rows.id == pair.id\n"
        ),
        "c1_0",
    ),
}


@pytest.mark.parametrize(("body", "array"), _HANDED_ON.values(), ids=_HANDED_ON.keys())
def test_every_unnest_that_emits_compiles(tmp_path, capsys, body, array):
    root = project(
        tmp_path / "project", {"main.pietto": HEAD.format(target="postgres") + body}
    )
    contract = json.loads(emission_contract("postgres"))
    contract["environment"].append(
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
    )
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    kind = "table" if "table result:" in body else "query"
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json", kind=kind)
    assert code == 0, out
    document = json.loads(out)
    assert document["status"] == "VERIFIED"
    assert re.search(rf'LATERAL ROWS FROM \(.*"{array}"\)', document["sql"])
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind=kind,
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission == out.encode()


_PLACE = "row_number() window(partition by id order by id)"


@pytest.mark.parametrize(
    "body",
    (
        f"    select:\n        id\n        place = {_PLACE}\n",
        "    let more = id + 1\n    where id > 0\n    select:\n        more\n"
        "        total = 1 + sum(id) window(partition by id)\n",
        f"    select id\n    qualify {_PLACE} <= 1\n    order by id\n    limit 2\n",
        "    left join orders on orders.id == parent.id\n    select:\n        id = parent.id\n"
        f"        place = {_PLACE.replace('id', 'parent.id', 2).replace('by id', 'by orders.id')}\n",
        "    group by nested\n    select nested, n = count()\n    having n > 1\n",
    ),
    ids=("window", "let", "qualify", "join", "having"),
)
def test_a_list_that_a_query_leaves_unread_compiles_beside_a_window(
    tmp_path, capsys, body
):
    """A stage hands on each column of its input: compile_query refused the list there."""
    root = project(
        tmp_path / "project",
        {
            "main.pietto": HEAD.format(target="postgres")
            + UNNEST_PARENT
            + "query result:\n    from parent\n"
            + body
        },
    )
    contract = json.loads(emission_contract("postgres"))
    contract["environment"].append(
        {"key": "identifier_case", "scope": "statement", "value": "quoted_exact"}
    )
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    assert code == 0, out
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert query.emission == out.encode()
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert loaded.slots == query.slots == ()


# A CROSS JOIN carries a Timestamp column beside the nested reads that PostgreSQL takes;
# MySQL refuses each of those at its own read or let.
TIMESTAMP_CROSS = {
    "unnest": (
        UNNEST_PARENT.replace(
            "            total\n", "            total\n            created_at\n"
        )
        + "query result:\n    from parent\n    let o = unnest(parent.nested)\n"
        + "    cross join o\n    select:\n        id = parent.id\n"
        + "        total = o.total\n",
        [
            ("collect_not_admitted", "collect", 24, 18),
            ("unnest_not_admitted", "unnest", 27, 5),
        ],
    ),
    "collect": (
        "query result:\n    let children:\n        from rows\n        select id\n"
        + "        order by id\n    from rows\n    cross join orders\n    select:\n"
        + "        id = rows.id\n        at = orders.created_at\n"
        + "        nested = collect children\n",
        [("collect_not_admitted", "collect", 23, 18)],
    ),
}


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize("shape", TIMESTAMP_CROSS)
def test_a_timestamp_beside_a_cross_join_and_a_nested_read(
    tmp_path, capsys, shape, dialect
):
    target = "postgres" if dialect == "postgres" else "mysql"
    body, expected = TIMESTAMP_CROSS[shape]
    head = HEAD.format(target=target).replace(
        "    created_at: Int\n", "    created_at: Timestamp\n"
    )
    root = project(tmp_path / dialect, {"main.pietto": head + body})
    contract = json.loads(emission_contract(target))
    for item in contract["sources"][1]["fields"]:
        if item["name"] == "created_at":
            item["representation"] = {
                "storage": {
                    "kind": "pg_timestamp" if target == "postgres" else "my_datetime",
                    "fractional_seconds": 6,
                },
                "nullable": False,
                "domain": {"kind": "timestamp"},
            }
    contract["environment"].append(
        {
            "key": "identifier_case",
            "scope": "statement",
            "value": "quoted_exact"
            if dialect == "postgres"
            else "lower_case_table_names=0",
        }
    )
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")

    code, out, _ = _emit(root, dialect, capsys, "--format", "json")
    document = json.loads(out)
    if dialect == "postgres":
        assert code == 0 and document["status"] == "VERIFIED"
        assert emission_public.decode_public(out.encode()) == document
        return
    assert code == 1 and document["status"] == "BLOCKED"
    assert [
        (
            item["code"],
            item["subject"]["detail"],
            item["subject"]["reference"],
            (item["location"]["line"], item["location"]["column"]),
        )
        for item in document["blockers"]
    ] == [
        ("PIE-B1003", detail, {"kind": kind, "position": 0}, (line, column))
        for detail, kind, line, column in expected
    ]


# Each corruption: the stand-in it lands in, the Collect column it changes
# (SIBLINGS: 0 is the closed LIMIT let, 1 the captured two-output let) and the
# one rule it breaks.


# One Collect child label at PostgreSQL's 63-byte identifier limit or past it.


# -- Real PostgreSQL Collect emission (D-S08-1..10) ---------------------------

# The staged-capture fixture has its own checked-arithmetic and static
# range-refusal witness below.


def test_the_public_document_describes_a_nested_column_and_its_rules(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = project(tmp_path / "top_k", sources("top_k"))
    (root / "contract.json").write_text(collecting.contract(), encoding="utf-8")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    document = json.loads(out)
    assert (code, document["status"]) == (0, "VERIFIED")
    assert document["format"] == "pietto.sql-emission.v1"
    assert emission_public.decode_public(out.encode()) == document
    flat, nested_column = document["columns"]
    assert flat["logical_type"]["kind"] == "builtin"
    assert flat["correspondence"]["sql_symbol"] == 1

    def ref(kind, position):
        return {"kind": kind, "position": position}

    def element(ordinal, label):
        builtin = {"kind": "builtin", "name": "Int", "parameters": None}
        return {
            "ordinal": ordinal,
            "label": label,
            "logical_type": builtin,
            "nullable": False,
        }

    # Q1 (a): one `collection` entry; its count and arrays are physical
    # statement columns 2, 3 and 4 under the field's and children's labels.
    assert nested_column == {
        "ordinal": 1,
        "label": "recent_orders",
        "logical_type": {
            "kind": "collection",
            "name": None,
            "parameters": None,
            "element": [element(0, "id"), element(1, "total")],
        },
        "nullable": False,
        "representation": {
            "carrier": "pg_column_arrays_v1",
            "columns": [
                {"role": "count", "sql_symbol": 2},
                {
                    "role": "field",
                    "child": 0,
                    "storage": {"kind": "pg_int8"},
                    "sql_symbol": 3,
                },
                {
                    "role": "field",
                    "child": 1,
                    "storage": {"kind": "pg_int8"},
                    "sql_symbol": 4,
                },
            ],
        },
        "correspondence": {
            "collect": ref("collect", 0),
            "use": ref("expression_block_use", 0),
            "producer": ref("definition", 2),
            "children": [ref("export", 0), ref("export", 1)],
            "export": ref("export", 3),
            "sql_symbol": 2,
        },
    }
    assert document["sql"].startswith(
        'SELECT "s1"."id" AS "id", "g0"."n" AS "recent_orders", '
        '"g0"."a0" AS "id", "g0"."a1" AS "total" FROM '
    )
    (binding,) = [
        item["evidence"]
        for item in document["requirements"]
        if item["denominator"] == "generated" and item["kind"] == "collect_lateral"
    ]
    assert binding == [
        {
            "use": ref("expression_block_use", 0),
            "producer": ref("definition", 2),
            "terminal": ref("result_boundary", 0),
            "children": [ref("export", 0), ref("export", 1)],
        }
    ]
    # R27 owns the three COLLECTION demands and every generated Collect part.
    collect_rules = [
        (item["denominator"], item["kind"], item["subject"])
        for item in document["requirements"]
        if item["rule"] == "R27"
    ]
    assert collect_rules == [
        ("original", "collection", ref("collect", 0)),
        ("original", "collection", ref("collect", 0)),
        ("original", "collection", ref("export", 3)),
        ("generated", "collect_lateral", ref("collect", 0)),
        ("generated", "collect_count", ref("export", 3)),
        ("generated", "collect_array", ref("export", 0)),
        ("generated", "collect_array", ref("export", 1)),
        ("generated", "collect_ordinal", ref("relation_order", 0)),
    ]
    assert all(
        item["kind"] != "collection" or item["rule"] == "R27"
        for item in document["requirements"]
    )
    roles = {item["role"] for item in document["ranges"]}
    assert {
        "collect_lateral_open",
        "collect_lateral_close",
        "collect_on_true",
        "collect_count",
        "collect_array",
        "collect_array_order",
        "collect_scope",
        "collect_reference",
        "collect_carrier_column",
        "ordinal_window",
        "ordinal_column",
    } <= roles
    sql = document["sql"].encode()
    for item in document["ranges"]:
        if item["role"] == "collect_on_true":
            assert sql[item["start"] : item["end"]] == b" ON TRUE"
        if item["role"] == "collect_count" and item["kind"] == "syntax":
            assert sql[item["start"] : item["end"]] == b"COUNT(*)"

    code, out, text = _emit(root, "postgres", capsys, "--format", "text")
    assert code == 0 and text == ""
    lines = out.splitlines()
    assert lines[0] == "pietto.sql-emission.v1 VERIFIED"
    start = lines.index("columns (2):")
    assert json.loads(lines[start + 2].strip()) == nested_column
    assert not any(sentinel in out for sentinel in SENTINELS)


def test_a_distinct_let_is_wrapped_by_its_ordinal_at_the_read(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = project(tmp_path / "distinct", sources("distinct_producer"))
    (root / "contract.json").write_text(collecting.contract(), encoding="utf-8")
    _, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    document = json.loads(out)
    assert emission_public.decode_public(out.encode()) == document
    roles = [item["role"] for item in document["ranges"]]
    assert roles.count("distinct_wrapper_open") == roles.count("distinct_wrapper_close")
    assert roles.count("distinct_wrapper_open") == 1
    kinds = [
        item["kind"]
        for item in document["requirements"]
        if item["kind"].startswith("collect_")
    ]
    # The ordinal belongs to the wrapper, so it follows the arrays.
    assert kinds == ["collect_lateral", "collect_count", "collect_array"] + [
        "collect_ordinal"
    ]


def test_mysql_refuses_a_captured_collect_beside_a_table_function_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    files = sources("top_k", "mysql")
    files["main.pietto"] = files["main.pietto"].replace(
        "    from rows\n    select:\n        id\n        recent_orders",
        "    from rows\n    where exists series\n    select:\n        id\n"
        "        recent_orders",
    ) + (
        "query series:\n    from generate_series(1, 3, 1) as n\n    select:\n        n\n"
    )
    root = project(tmp_path / "mysql", files)
    (root / "contract.json").write_text(collecting.contract("mysql"), encoding="utf-8")
    _, out, _ = _emit(root, "mysql", capsys, "--format", "json")
    document = json.loads(out)
    # F-2: never also the correlated ORDER/LIMIT read refusal at the Collect.
    assert [item["subject"]["detail"] for item in document["blockers"]] == [
        "table_function_not_admitted",
        "collect_not_admitted",
    ]


# A captured Top-K let with a literal in its WHERE and SELECT under a parent
# with its own WHERE literal and two literal columns around the Collect.
BIND_SAFE = """query result:
    let recent:
        capture rows
        from orders
        where orders.customer_id == rows.id and orders.total > 5
        select:
            id
            k = 11
        order by created_at desc, id
        limit 2
    from rows
    where rows.id > 1
    select:
        id
        tag = 3
        recent_orders = collect recent
        z = 4
"""
# A relation over JOINs, whose captured fields its inputs have: `other` may be None in `rows`,
# not in the rows that the INNER JOIN keeps, and `last` is None where the LEFT JOIN has no row.
OVER_JOINS = """table paired:
    from rows
    let up = rows
    inner join up on rows.other == up.id
    left join orders on orders.id == up.other
    select id = rows.id, rows.other, last = orders.id
table kept:
    from paired
    select id, other, last
query result:
    let lines:
        capture kept
        from orders
        where orders.customer_id == {test}
        select id, total
        order by id
    from kept
    select id, lines = collect lines
"""


@pytest.mark.parametrize("field", ("id", "other", "last"))
def test_a_let_collects_beside_each_row_of_a_relation_over_joins(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], field: str
) -> None:
    body = OVER_JOINS.format(test=f"kept.{field}")
    root = _listed_root(tmp_path / field, body, "postgres")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    emitted = json.loads(out)
    assert (code, emitted["status"]) == (0, "VERIFIED"), emitted
    assert emission_public.decode_public(out.encode()) == emitted
    column = {"id": "c0", "other": "c1", "last": "c2"}[field]
    sql = emitted["sql"]
    assert re.search(rf'WHERE \("s\d+"\."customer_id" = "s\d+"\."{column}"\)', sql), sql


# The rows of a JOIN: a field of either input, a computed value and a field that the LEFT JOIN
# may leave out, for each row of a relation that computes the captured key.
JOINED_ROWS = """query named:
    from orders
    left join rows on rows.id == orders.customer_id
    select:
        id = orders.id
        customer_id = orders.customer_id
        name = rows.id
        twice = orders.total * 2
query keyed:
    from rows
    let up = rows
    inner join up on rows.other == up.id
    select id = rows.id, k = up.id + 1
query result:
    let lines:
        capture keyed
        from named
        where named.customer_id == keyed.k
        select id, name, twice
        order by id
    from keyed
    select id, lines = collect lines
"""


def test_a_let_collects_the_rows_of_a_join(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = _listed_root(tmp_path / "pg", JOINED_ROWS, "postgres")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    emitted = json.loads(out)
    assert (code, emitted["status"]) == (0, "VERIFIED"), emitted
    assert emission_public.decode_public(out.encode()) == emitted
    sql = emitted["sql"]
    # The JOIN stands in a CTE of its own; the let reads its columns beside each row.
    assert re.search(r'^WITH "p0" AS \(SELECT .* LEFT JOIN ', sql), sql
    assert sql.count("ARRAY_AGG(") == 3, sql
    assert re.search(r'WHERE \("s\d+"\."c1" = "s\d+"\."c1"\)', sql), sql
    root = _listed_root(tmp_path / "my", JOINED_ROWS, "mysql")
    code, out, _ = _emit(root, "mysql", capsys, "--format", "json")
    assert (code, json.loads(out)["status"]) == (1, "BLOCKED")
    assert {item["subject"]["detail"] for item in json.loads(out)["blockers"]} == {
        "collect_not_admitted"
    }


# Header parameters read by the parent's WHERE and column and by the let.
HEADER = """query result(cutoff: Int, floor: Int):
    let recent:
        capture rows
        from orders
        where orders.customer_id == rows.id and orders.total > cutoff
        select:
            id
            total
        order by created_at desc, id
        limit 2
    from rows
    where rows.id > floor
    select:
        id
        bump = id + floor
        recent_orders = collect recent
"""


def _placeholders(sql: str) -> list[int]:
    return [int(item) for item in re.findall(r"\$(\d+)", sql)]


def test_a_collected_lets_native_occurrences_follow_the_rendered_order(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    files = {"main.pietto": HEAD.format(target="postgres") + BIND_SAFE}
    root = project(tmp_path / "bind-safe", files)
    document = collecting.contract(parameters=True)
    (root / "contract.json").write_text(document, encoding="utf-8")
    _, out, _ = _emit(
        root, "postgres", capsys, "--format", "json", "--literal-policy", "bind-safe"
    )
    emitted = json.loads(out)
    assert emitted["status"] == "VERIFIED"
    assert emission_public.decode_public(out.encode()) == emitted
    sql = emitted["sql"]
    # H10: the let's own literals render inside the lateral, after the
    # parent's SELECT list, and are numbered there.
    assert _placeholders(sql) == [1, 2, 3, 4, 5]
    assert sql.index("$3") < sql.index(" LEFT JOIN LATERAL (") < sql.index("$4")
    values = {item["slot"]: item["value"] for item in emitted["fixed_values"]}
    uses = emitted["parameter_uses"]
    assert [values[use["slot"]] for use in uses] == ["1", "3", "4", "11", "5"]
    assert [use["server_index"] for use in uses] == [1, 2, 3, 4, 5]
    starts = [use["range"]["start"] for use in uses]
    assert starts == sorted(starts)
    assert all(
        sql.encode()[use["range"]["start"] : use["range"]["end"]].decode()
        == f"${use['server_index']}"
        for use in uses
    )


def test_a_collected_let_reads_header_parameters_in_rendered_order(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    files = {"main.pietto": HEAD.format(target="postgres") + HEADER}
    root = project(tmp_path / "header", files)
    document = collecting.contract(parameters=True)
    (root / "contract.json").write_text(document, encoding="utf-8")
    _, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    emitted = json.loads(out)
    assert emitted["format"] == "pietto.sql-emission.v2"
    assert emission_public.decode_public(out.encode()) == emitted
    sql = emitted["sql"]
    # floor (parameter 1) is read twice before the lateral, cutoff inside it.
    assert _placeholders(sql) == [1, 1, 2]
    assert sql.index("$1") < sql.index(" LEFT JOIN LATERAL (") < sql.index("$2")
    assert [
        (use["owner"], use["server_index"]) for use in emitted["parameter_uses"]
    ] == [
        ({"kind": "parameter", "parameter": 1}, 1),
        ({"kind": "parameter", "parameter": 1}, 1),
        ({"kind": "parameter", "parameter": 0}, 2),
    ]
    reads = {item["name"]: len(item["reads"]) for item in emitted["parameters"]}
    assert reads == {"cutoff": 1, "floor": 2}
    # `id + floor` waits for both: the let's read reaches the relation.
    (obligation,) = emitted["binding_obligations"]
    assert (obligation["kind"], obligation["parameters"]) == (
        "int_range_representable",
        [0, 1],
    )


def test_emitting_a_collect_does_not_load_execution_drivers(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = project(tmp_path / "compile", sources("top_k"))
    (root / "contract.json").write_text(collecting.contract(), encoding="utf-8")
    drivers = ("psycopg", "mysql.connector", "adbc_driver_manager")
    before = set(sys.modules)
    code, _, _ = _emit(root, "postgres", capsys, "--format", "json")
    assert code == 0
    assert not any(name.startswith(drivers) for name in set(sys.modules) - before)


@pytest.mark.parametrize(
    "name",
    [p.name for p in oracle.programs() if isinstance(p.spec, oracle.Collect)],
)
def test_every_literal_oracle_collect_program_emits_on_postgres(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    # D-T1: the literal oracle's Collect family is S08's emission corpus; its
    # values are compared on a real PostgreSQL by the native run (D71.11).
    program = oracle.program(name)
    root = tmp_path / name
    root.mkdir()
    for path, text in program.files:
        (root / path).write_text(text, encoding="utf-8")
    (root / "contract.json").write_text(collecting.oracle_contract(), encoding="utf-8")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    document = json.loads(out)
    assert (code, document["status"]) == (0, "VERIFIED"), document["blockers"]
    assert emission_public.decode_public(out.encode()) == document
    spec = program.spec
    assert isinstance(spec, oracle.Collect)
    lets = spec.lets
    assert document["sql"].count(" LEFT JOIN LATERAL (") == len(lets)
    nested_columns = [
        c for c in document["columns"] if c["logical_type"]["kind"] == "collection"
    ]
    assert [c["label"] for c in nested_columns] == [let.name for let in lets]
    assert [
        [e["label"] for e in c["logical_type"]["element"]] for c in nested_columns
    ] == [[*let.select, *(("n",) if let.group is not None else ())] for let in lets]


# -- The strict public decoder learns the nested shapes (AC-F7, D-S08-11) -----


# D73.05: a nested GROUP BY key and a SELECT DISTINCT field of a reader
# without JOIN inputs, over a let ordered by a declared unique key. PostgreSQL
# groups and deduplicates by the count and every array carrier, so equal
# decoded children are one group; MySQL keeps its Collect refusal.
KEYED_LATERAL = (
    'WITH "p0" AS (SELECT '
    '"g0"."n" AS "c1", "g0"."a0" AS "c1_0" FROM "public"."rows" AS "s1" '
    'LEFT JOIN LATERAL (SELECT COUNT(*) AS "n", ARRAY_AGG("e0"."c0" '
    'ORDER BY "e0"."c1") AS "a0" FROM (SELECT "t0"."c0" AS "c0", '
    'ROW_NUMBER() OVER (ORDER BY "t0"."c1" ASC) AS "c1" FROM (SELECT '
    '"t1"."c2" AS "c0", "t1"."c0" AS "c1" FROM (SELECT "s0"."id" AS '
    '"c0", "s0"."total" AS "c2" FROM "public"."orders" AS "s0" WHERE '
    '("s0"."customer_id" = "s1"."id")) AS "t1") AS "t0" ORDER BY '
    '"t0"."c1" ASC) AS "e0") AS "g0" ON TRUE), '
)
NESTED_KEYS = {
    "group": KEYED_LATERAL
    + (
        '"p1" AS (SELECT "s2"."c1" AS "c0", "s2"."c1_0" '
        'AS "c0_0", COUNT(*) AS "c1" FROM "p0" AS "s2" GROUP BY "s2"."c1", '
        '"s2"."c1_0") SELECT "t4"."c0" AS "totals", "t4"."c0_0" AS "total", '
        '"t4"."c1" AS "n" FROM "p1" AS "t4"'
    ),
    "distinct": KEYED_LATERAL
    + (
        '"p1" AS (SELECT "s2"."c1" AS "c0", "s2"."c1_0" AS '
        '"c0_0" FROM "p0" AS "s2") SELECT DISTINCT "t1"."c0" AS "totals", '
        '"t1"."c0_0" AS "total" FROM "p1" AS "t1"'
    ),
}


@pytest.mark.parametrize("case", sorted(NESTED_KEYS))
def test_a_nested_key_is_compared_by_each_carrier_on_postgres_only(
    tmp_path: Path, capsys, case: str
) -> None:
    expected = NESTED_KEYS[case]
    documents = {}
    for dialect in ("postgres", "mysql"):
        root = project(tmp_path / dialect, keyed_sources(case, dialect))
        (root / "contract.json").write_text(
            collecting.contract(dialect), encoding="utf-8"
        )
        code, out, _ = _emit(root, dialect, capsys, "--format", "json")
        documents[dialect] = json.loads(out)
        assert code == (0 if dialect == "postgres" else 1), out
        if dialect == "postgres":
            query = execution.compile_query(
                root,
                module="main.pietto",
                kind="query",
                name="result",
                dialect="postgres",
                emission_contract="contract.json",
            )
            assert query.emission == out.encode()
    postgres, mysql = documents["postgres"], documents["mysql"]
    assert postgres["status"] == "VERIFIED"
    assert postgres["sql"] == expected
    (key,) = (c for c in postgres["columns"] if c["label"] == "totals")
    assert key["logical_type"]["kind"] == "collection"
    assert [c["role"] for c in key["representation"]["columns"]] == ["count", "field"]
    assert mysql["status"] == "BLOCKED"
    assert [
        (b["code"], b["subject"]["detail"], b["location"]["line"])
        for b in mysql["blockers"]
    ] == [("PIE-B1003", "collect_not_admitted", 25)]


@pytest.mark.parametrize("keys", ("totals, id", "id, totals"))
def test_a_nested_key_beside_a_unique_key_compiles(tmp_path: Path, keys: str) -> None:
    # Only `id` names the groups: a nested field is in no class of equal values.
    files = keyed_sources("group")
    files["main.pietto"] = files["main.pietto"].replace(
        "group by totals", f"group by {keys}"
    )
    root = project(tmp_path / "p", files)
    (root / "contract.json").write_text(
        collecting.contract("postgres"), encoding="utf-8"
    )
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="postgres",
        emission_contract="contract.json",
    )
    assert json.loads(query.emission or "")["status"] == "VERIFIED"


# A carried nested field beside a scalar after `where`, without JOIN inputs or
# DISTINCT, stays BLOCKED whatever else the project reads of its parent.
_CARRY_READER = (
    "query result:\n    from parent\n    where id > 0\n    select:\n        id\n"
    "        totals\n"
)
_OUTER_CARRY = (
    "query outer:\n    from rows\n    let p = parent\n"
    "    left join p on rows.id == p.id\n    select:\n        id = rows.id\n"
    "        totals = p.totals\n"
)


@pytest.mark.parametrize("beside", ["", _OUTER_CARRY], ids=["alone", "outer"])
def test_a_carried_nested_field_stays_blocked_beside_any_reader(
    tmp_path: Path, capsys, beside: str
) -> None:
    parent = keyed_sources("group")["main.pietto"].split("query result:")[0]
    text = parent + beside + _CARRY_READER
    root = project(tmp_path / "project", {"main.pietto": text})
    (root / "contract.json").write_text(collecting.contract(), encoding="utf-8")
    code, out, _ = _emit(root, "postgres", capsys, "--format", "json")
    document = json.loads(out)
    assert code == 1 and document["status"] == "BLOCKED", out
    line = text.splitlines().index("        totals") + 1
    assert [
        (b["code"], b["subject"]["detail"], b["location"]["line"])
        for b in document["blockers"]
    ] == [("PIE-B1003", "expression_evidence_missing", line)]
