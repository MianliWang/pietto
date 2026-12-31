"""The `pietto contract` command group: its usage, its catalog query text, exit codes and the
members of its JSON documents."""

from pathlib import Path
import re

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract


def test_the_group_is_a_command_with_three_subcommands():
    top = cli.run("--help")
    assert "emit-change,contract,package,import}" in "".join(top.text.split())
    alone = cli.run("contract")
    assert (alone.code, alone.out) == (2, b"")
    assert alone.err.decode().endswith(
        "pietto contract: error: the following arguments are required: "
        "{snapshot-query,draft,check}\n"
    )
    group = cli.run("contract", "--help")
    assert group.code == 0 and "{snapshot-query,draft,check}" in group.text
    query = cli.run("contract", "snapshot-query", "--help")
    # Each client line asks for UTF-8: a client converts names to its own character set.
    for line in [
        "PGCLIENTENCODING=UTF8 psql -X -At -v ON_ERROR_STOP=1 -f snapshot.sql > catalog.json",
        "mysql --default-character-set=utf8mb4 -N -B -r < snapshot.sql > catalog.json",
    ]:
        assert "".join(line.split()) in "".join(query.text.split())


@pytest.mark.parametrize(
    ("dialect", "own"),
    [
        (
            "postgres",
            "n.nspname OPERATOR(pg_catalog.<>) 'information_schema'"
            " AND pg_catalog.left(n.nspname, 3) OPERATOR(pg_catalog.<>) 'pg_'",
        ),
        (
            "mysql",
            "t.TABLE_SCHEMA NOT IN ('mysql', 'information_schema', 'performance_schema', 'sys')",
        ),
        ("duckdb", "r.schema_name NOT IN ('information_schema', 'pg_catalog')"),
        ("sqlite", "l.schema = 'main'"),
    ],
)
def test_the_query_reads_every_schema_but_the_servers_own(dialect: str, own: str):
    run = cli.run("contract", "snapshot-query", "--dialect", dialect)
    assert (run.code, run.err) == (0, b"")
    assert run.text.startswith(("SELECT ", "WITH ")) and run.text.endswith(";\n")
    assert "'pietto.catalog-snapshot.v1'" in run.text and f"'{dialect}'" in run.text
    assert own in run.text
    # PostgreSQL lists a foreign key to a partitioned table once more for each partition.
    parent = "w.oid OPERATOR(pg_catalog.=) k.conparentid"
    assert (parent in run.text) == (dialect == "postgres")


def test_the_postgresql_query_names_no_column_that_a_server_may_lack():
    """One text serves PostgreSQL 15 to 18: a newer column is read by its quoted name out of
    `to_jsonb`, or by a bare name that is the NULL of `absent` where the server has none. Where
    `d` has no column `x`, `d.x` calls a function `x` that any role may have made: PostgreSQL 14 has
    no `datlocprovider`."""
    query = cli.run("contract", "snapshot-query", "--dialect", "postgres").text
    locales = (
        "datlocprovider",
        "datlocale",
        "daticurules",
        "colllocale",
        "collicurules",
    )
    for column in (*locales, "conenforced"):
        assert f".{column}" not in query, column
    assert all(f"NULL::pg_catalog.text AS {column}" in query for column in locales)


def test_the_postgresql_query_leaves_no_name_to_the_search_path():
    """A superuser may run it in the database of another role, which decides its `search_path`."""
    for options in ((), ("--schema", "app", "--schema", "o'k")):
        query = cli.run(
            "contract", "snapshot-query", "--dialect", "postgres", *options
        ).text
        assert contract.unqualified(query) == []
        named = [m.span() for m in re.finditer(r"pg_catalog\.", query)]
        assert named
        for start, end in named:
            assert contract.unqualified(query[:start] + query[end:]), query[start:][:60]
    for bare in (
        "SELECT CASE a.oid WHEN 100 THEN 1 END",
        "SELECT k.contype IN ('p', 'u')",
        "SELECT 1 FROM pg_catalog.pg_class JOIN pg_catalog.pg_type USING (oid)",
        "SELECT a.x OPERATOR(public.=) a.y",
    ):
        assert contract.unqualified(bare), bare


def test_a_table_whose_children_are_gone_has_none():
    """`relhassubclass` stays true after the last child is dropped, until an ANALYZE."""
    query = cli.run("contract", "snapshot-query", "--dialect", "postgres").text
    assert (
        "'has_children', c.relhassubclass AND EXISTS (\n"
        "        SELECT 1 FROM pg_catalog.pg_inherits i"
        " WHERE i.inhparent OPERATOR(pg_catalog.=) c.oid)," in query
    )


def test_the_postgresql_query_looks_up_one_column_of_each_descendant():
    """Before PostgreSQL 18 a NOT NULL column asks its table's descendants. A join with `pg_attribute`
    there lets the planner read every column of the database again for each column."""
    query = cli.run("contract", "snapshot-query", "--dialect", "postgres").text
    assert "THEN c.relhassubclass AND EXISTS (" in query
    assert "JOIN pg_catalog.pg_attribute da" not in query
    assert "AND da.attname OPERATOR(pg_catalog.=) a.attname" in query


def test_the_sqlite_query_marks_the_result_of_each_subquery_as_json():
    """From 3.54.0 on SQLite takes the result of a subquery for a text, also a JSON function's."""
    query = cli.run("contract", "snapshot-query", "--dialect", "sqlite").text
    assert query.count("(SELECT json_group_array(") == 4
    assert query.count("json((SELECT json_group_array(") == 4
    assert "'relations', json(COALESCE((" in query


def test_schema_names_are_each_targets_literals():
    def query(dialect: str, *schemas: str) -> str:
        options = [part for schema in schemas for part in ("--schema", schema)]
        return cli.run(
            "contract", "snapshot-query", "--dialect", dialect, *options
        ).text

    listed = "n.nspname OPERATOR(pg_catalog.=) ANY (ARRAY[{}]::pg_catalog.name[])"
    assert listed.format("'app', 'o''k'") in query("postgres", "o'k", "app", "app")
    assert listed.format(r"E'\141\134\142'") in query("postgres", "a\\b")
    assert "t.TABLE_SCHEMA IN (CAST(X'C3A9' AS CHAR CHARACTER SET utf8mb4))" in query(
        "mysql", "é"
    )
    assert "l.schema IN ('aux', 'main')" in query("sqlite", "main", "aux")
    empty = cli.run("contract", "snapshot-query", "--dialect", "duckdb", "--schema", "")
    assert (empty.code, empty.out) == (2, b"")
    assert (
        empty.err
        == b'pietto contract snapshot-query: error: --schema "" is no duckdb schema name\n'
    )


DRAFT_MEMBERS = [
    "format",
    "ok",
    "dialect",
    "diagnostics",
    "errors",
    "contract",
    "module",
    "review",
    "written",
]
ITEM_MEMBERS = ["detail", "source", "relation", "field", "column", "related", "note"]
CHECK_MEMBERS = [
    "format",
    "ok",
    "dialect",
    "contract",
    "snapshot",
    "diagnostics",
    "errors",
    "findings",
]


def test_documents_and_exit_codes(tmp_path: Path):
    root = contract.project(tmp_path, "sqlite")
    snapshot = contract.write_snapshot(tmp_path, "sqlite")
    run = contract.draft(root, "sqlite", "--from", snapshot)
    assert (run.code, list(run.json), run.json["format"]) == (
        0,
        DRAFT_MEMBERS,
        "pietto.contract-draft.v1",
    )
    assert list(run.json["review"][0]) == ITEM_MEMBERS
    assert (run.json["module"], run.json["written"]) == (None, [])
    assert not (root / "contract.json").exists()

    none = contract.draft(root, "sqlite")
    assert (none.code, list(none.json), none.json["contract"]) == (
        2,
        DRAFT_MEMBERS,
        None,
    )
    assert none.json["errors"] == [
        {
            "kind": "usage",
            "message": "Name at least one input with --from.",
            "path": None,
        }
    ]
    outside = cli.run(
        "contract",
        "draft",
        "--project",
        root,
        "--dialect",
        "sqlite",
        "--from",
        snapshot,
        "--emission-contract",
        "../contract.json",
    )
    assert (outside.code, outside.json["errors"][0]["kind"]) == (2, "output_path")

    assert contract.draft(root, "sqlite", "--from", snapshot, "--write").code == 0
    clean = contract.check(root, snapshot, "--format", "json")
    assert (clean.code, list(clean.json), clean.json["format"]) == (
        0,
        CHECK_MEMBERS,
        "pietto.contract-check.v1",
    )
    assert clean.json["contract"] == "contract.json"
    missing = cli.run(
        "contract",
        "check",
        "--project",
        root,
        "--emission-contract",
        "absent.json",
        "--against",
        snapshot,
        "--format",
        "json",
    )
    assert (missing.code, missing.json["errors"][0]["kind"]) == (
        2,
        "emission_contract_read",
    )


def test_a_project_that_does_not_check_stops_both_commands(tmp_path: Path):
    root = cli.project(tmp_path, {"main.pietto": "shape S:\n    x: Missing\n"})
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    run = contract.draft(root, "postgres", "--from", snapshot)
    assert (run.code, run.json["ok"], run.json["errors"]) == (2, False, [])
    assert run.json["diagnostics"][0]["code"].startswith("PIE-S")
    (root / "contract.json").write_text("{}", encoding="utf-8")
    checked = contract.check(root, snapshot)
    assert checked.code == 2 and checked.out == b""
    assert b"PIE-S" in checked.err
