"""Only emit-change may report SQL for a change, and only for one checked block."""

from pathlib import Path

import pytest

import _pietto_cli_public as cli
import _pietto_sql_emission as probe

SOURCE = """shape Sales:
    id: Int
    active: Bool

change planned:
    create table app.sales: Sales
    alter table app.sales add column note: Text | None
    alter table app.sales rename column note to memo
    insert into app.sales:
        id = 1
        active = True
        memo = None
    update app.sales:
        set memo = "O'Brien"
        set active = False
        where id == 1
    delete from app.sales:
        where memo is None
    drop table app.sales

change unrelated:
    drop table untouched
"""
FILE = ["main.pietto", "--name", "planned"]
PROJECT = ["--project", ".", "--module", "main.pietto", "--name", "planned"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb", "sqlite"])
def test_change_statement_order_quoting_and_evidence(tmp_path: Path, dialect: str):
    cli.source(tmp_path, SOURCE)
    run = cli.run("emit-change", *FILE, "--dialect", dialect, cwd=tmp_path)
    assert (run.code, run.err) == (0, b"")
    report = run.json
    assert report["format"] == "pietto.change-sql.v1"
    assert report["command"] == "emit-change" and report["ok"]
    assert report["catalog"] == "not_read" and report["execution"] == "not_run"
    assert report["path"] == "main.pietto" and report["name"] == "planned"
    assert report["dialect"] == dialect and report["external_tables"] == []
    assert report["diagnostics"] == report["errors"] == []

    steps = report["statements"]
    assert [(s["line"], s["column"]) for s in steps] == [
        (line, 5) for line in (6, 7, 8, 9, 13, 17, 19)
    ]
    assert all(
        s["binding"] == "unknown" and s["columns"] == "file_declarations" for s in steps
    )
    assert steps[0]["shape"] == {"name": "Sales", "line": 6, "column": 29}
    assert steps[4]["predicate_declaration_line"] == 2
    assert steps[5]["predicate_declaration_line"] == 7
    assert steps[4]["review"] == steps[5]["review"] == "predicate_may_match_every_row"
    assert steps[6]["review"] == "removes_table_and_data"
    integer, boolean, yes, no = (
        ("INTEGER", "INTEGER", "1", "0")
        if dialect == "sqlite"
        else ("BIGINT", "BOOLEAN", "TRUE", "FALSE")
    )
    quote = "`" if dialect in ("mysql", "sqlite") else '"'
    expected = [
        f'CREATE TABLE "app"."sales" ("id" {integer} NOT NULL, "active" {boolean} NOT NULL)',
        'ALTER TABLE "app"."sales" ADD COLUMN "note" TEXT',
        'ALTER TABLE "app"."sales" RENAME COLUMN "note" TO "memo"',
        f'INSERT INTO "app"."sales" ("id", "active", "memo") VALUES (1, {yes}, NULL)',
        f"""UPDATE "app"."sales" SET "memo" = 'O''Brien', "active" = {no} WHERE "sales"."id" = 1""",
        'DELETE FROM "app"."sales" WHERE "sales"."memo" IS NULL',
        'DROP TABLE "app"."sales"',
    ]
    assert [s["sql"] for s in steps] == [sql.replace('"', quote) for sql in expected]


def test_change_project_selects_one_module_and_reports_external_tables(tmp_path: Path):
    other = """change planned:
    alter table z.items add column label: Text | None
    delete from z.items:
        where label is not None
    drop table archive
"""
    root = cli.project(
        tmp_path,
        {
            "main.pietto": other,
            "other.pietto": SOURCE,
            "outside/ignored.pietto": SOURCE,
        },
    )
    result = cli.run(
        "emit-change", *PROJECT, "--dialect=postgres", "--format=json", cwd=root
    )
    assert result.code == 0 and result.err == b""
    assert result.json["external_tables"] == ["z.items", "archive"]
    steps = result.json["statements"]
    assert [s["kind"] for s in steps] == ["add_column", "delete", "drop_table"]
    assert steps[1]["columns"] == "external_unverified"
    assert steps[1]["sql"].endswith('WHERE "items"."label" IS NOT NULL')
    assert steps[1]["comparison"] == "native"
    assert steps[1]["predicate_declaration_line"] == 2

    for module, name, kind in [
        ("missing.pietto", "planned", "module_not_found"),
        ("outside/ignored.pietto", "planned", "module_not_found"),
        ("main.pietto", "unrelated", "change_not_found"),
    ]:
        args = ["--project=.", "--module", module, "--name", name]
        result = cli.run("emit-change", *args, "--dialect=postgres", cwd=root)
        assert result.code == 2 and result.json["errors"][0]["kind"] == kind
        assert result.json["statements"] == result.json["external_tables"] == []


@pytest.mark.parametrize(
    "hidden",
    [
        "\u00ad",  # soft hyphen
        "\u034f",  # combining grapheme joiner
        "\u061c",  # Arabic letter mark
        "\u3164",  # Hangul filler
        "\ufe0f",  # variation selector-16
        "\u200b",  # zero width space
        "\u200d",  # zero width joiner
        "\u200f",  # right-to-left mark
        "\u2028",  # line separator
        "\u2029",  # paragraph separator
        "\u202e",  # right-to-left override
        "\u2060",  # word joiner
        "\u2066",  # left-to-right isolate
        "\ufeff",  # zero width no-break space
        "\U000e0041",  # tag Latin capital letter A
        "\U000e0100",  # variation selector-17
    ],
)
def test_change_text_refuses_invisible_and_direction_changing_characters(
    tmp_path: Path, hidden: str
):
    """The generated SQL is read by a person. Text that hides a character or
    reorders what is shown is refused, and the message names the character."""
    source = SOURCE.replace('"O\'Brien"', f'"safe{hidden};-- shown"')
    assert source != SOURCE
    root = cli.project(tmp_path, {"main.pietto": source})
    message = (
        "Use change text without invisible or direction-changing characters "
        f"(found U+{ord(hidden):04X})."
    )
    checked = cli.run("check", "main.pietto", "--format", "json", cwd=root)
    emitted = cli.run("emit-change", *FILE, "--dialect=postgres", cwd=root)
    for result in (checked, emitted):
        assert result.code == 1 and result.err == b""
        assert not result.json["ok"] and result.codes == ["PIE-P1000"]
        diagnostic = result.json["diagnostics"][0]
        assert diagnostic["message"] == message
        assert (diagnostic["location"]["line"], diagnostic["location"]["column"]) == (
            14,
            20,
        )
    assert emitted.json["statements"] == []


@pytest.mark.parametrize("visible", ["é", "中文", "\u00a0", "🙂", "\u2764", "a\u0301"])
def test_change_text_keeps_visible_characters(tmp_path: Path, visible: str):
    source = SOURCE.replace('"O\'Brien"', f'"{visible}"')
    root = cli.project(tmp_path, {"main.pietto": source})
    result = cli.run("emit-change", *FILE, "--dialect=postgres", cwd=root)
    assert result.code == 0 and result.json["ok"]
    assert any(visible in step["sql"] for step in result.json["statements"])


def test_change_needs_the_namespace_of_a_postgres_table_named_like_a_system_relation(
    tmp_path: Path,
):
    """PostgreSQL searches pg_catalog first: after CREATE TABLE pg_settings a bare
    `UPDATE pg_settings` changes the session's settings, not the new table."""
    body = """change settings:
    create table {0}pg_settings:
        name: Text
    alter table {0}pg_settings rename column name to title

change existing:
    drop table {0}pg_settings
"""
    shown = "PostgreSQL reads the name 'pg_settings' as its own relation; write the "
    shown += "namespace of your table, or use another name."
    root = cli.project(tmp_path / "project", {"main.pietto": body.format("")})
    for name, line in (("settings", 2), ("existing", 7)):
        column = {"settings": 18, "existing": 16}[name]
        for where, path in ((tmp_path, "main.pietto"), (root, None)):
            cli.source(tmp_path, body.format(""))
            selector = [path] if path else PROJECT[:4]
            for dialect in ("postgres", "mysql", "duckdb", "sqlite"):
                args = (*selector, "--name", name, "--dialect", dialect)
                run = cli.run("emit-change", *args, cwd=where)
                if dialect != "postgres":
                    assert run.code == 0 and run.json["errors"] == [], run.out
                    continue
                assert run.code == 2 and not run.json["ok"]
                assert run.json["statements"] == run.json["external_tables"] == []
                message = f"Line {line}, column {column}: {shown}"
                assert run.json["errors"] == [
                    {"kind": "reserved_name", "message": message, "path": "main.pietto"}
                ]
    cli.source(tmp_path, body.format("public."))
    for name in ("settings", "existing"):
        args = ("main.pietto", "--name", name, "--dialect", "postgres")
        run = cli.run("emit-change", *args, cwd=tmp_path)
        assert run.code == 0, run.out
        assert '"public"."pg_settings"' in run.json["statements"][0]["sql"]


@pytest.mark.parametrize("selection", [FILE, PROJECT])
def test_change_rejects_an_invalid_sibling_before_reporting_sql(
    tmp_path: Path, selection
):
    source = SOURCE + "    drop table untouched\n"
    root = cli.project(tmp_path, {"main.pietto": source})
    result = cli.run("emit-change", *selection, "--dialect=duckdb", cwd=root)
    assert result.code == 1 and result.err == b""
    assert not result.json["ok"] and result.codes == ["PIE-P1000"]
    location = result.json["diagnostics"][0]["location"]
    assert (location["line"], location["column"]) == (23, 16)
    assert result.json["statements"] == result.json["external_tables"] == []


def test_change_checks_other_project_queries_and_keeps_warnings(tmp_path: Path):
    query = """shape Item:
    id: Int
source items: Item = postgres.table("fixture.items")
query pairs:
    from items
    let r = items
    left join r on items.id == r.id
    where r.id > 1
    select id = items.id
"""
    root = cli.project(tmp_path, {"main.pietto": SOURCE, "other.pietto": query})
    args = ["emit-change", *PROJECT, "--dialect=postgres"]
    warning = cli.run(*args, cwd=root)
    assert warning.code == 0 and warning.codes == ["PIE-S2383"]
    assert warning.json["statements"] and warning.json["ok"]
    cli.source(root, "query broken:\n    from missing\n    select id\n", "other.pietto")
    blocked = cli.run(*args, cwd=root)
    assert blocked.code == 1 and blocked.codes == ["PIE-S2301"]
    assert blocked.json["diagnostics"][0]["location"]["path"] == "other.pietto"
    assert blocked.json["statements"] == blocked.json["external_tables"] == []


def test_change_is_absent_from_query_artifacts_and_project_batches(tmp_path: Path):
    files, _ = probe.temporal_project(
        tmp_path,
        "postgres",
        "    from rows\n    select:\n        id\n",
        fields=(("id", "Int", False),),
        entry="query result:",
    )
    # Give the shared source a valid single-file postgres.table locator.
    query = files["main.pietto"].replace("opaque.locator.not.sql", "app.rows")
    cli.source(tmp_path, query)
    file = ["emit-sql", "main.pietto", "--dialect=postgres", "--format=json"]
    batch = [
        "emit-sql",
        "--project=.",
        "--all",
        "--dialect=postgres",
        "--format=json",
        "--emission-contract=contract.json",
    ]
    before = cli.run(*file, cwd=tmp_path)
    original = cli.run(*batch, cwd=tmp_path)
    cli.source(tmp_path, query + "\n" + SOURCE)
    assert before.code == 0 and cli.run(*file, cwd=tmp_path) == before
    updated = cli.run(*batch, cwd=tmp_path)
    assert original.code == updated.code == 0
    first, second = original.json, updated.json
    # The verified source identity changes even though the query does not.
    a, b = (
        doc["items"][0]["document"]["request"].pop("sources") for doc in (first, second)
    )
    assert a != b and first == second
    report = cli.run("emit-change", *PROJECT, "--dialect=postgres", cwd=tmp_path)
    assert report.code == 0 and report.json["statements"][0]["kind"] == "create_table"
    assert (
        cli.run(
            "emit-sql", *PROJECT, "--kind=change", "--dialect=postgres", cwd=tmp_path
        ).code
        == 2
    )


def test_change_requires_one_explicit_target_and_has_no_output_or_execution_flags(
    tmp_path: Path,
):
    cli.source(tmp_path, SOURCE)
    for extra in [
        [],
        ["--dialect=oracle"],
        ["--dialect=mysql", "--name=unrelated"],
        ["--dialect=mysql", "--project=."],
        ["--dialect=mysql", "--module=../a.pietto"],
        ["--dialect=mysql", "--output=new.sql"],
        ["--dialect=mysql", "--execute"],
    ]:
        result = cli.run("emit-change", *FILE, *extra, cwd=tmp_path)
        assert result.code == 2 and not result.out and result.err
    for selection, kind in [
        (["--project=."], "usage"),
        (["main.pietto", "--module=main.pietto"], "usage"),
        (["missing.pietto"], "file_read"),
    ]:
        result = cli.run(
            "emit-change", *selection, "--name=planned", "--dialect=mysql", cwd=tmp_path
        )
        assert result.code == 2 and not result.err
        assert result.json["errors"][0]["kind"] == kind
        assert result.json["statements"] == result.json["external_tables"] == []
    assert [p.name for p in tmp_path.iterdir()] == ["main.pietto"]


def test_preceding_change_preserves_sql_for_empty_recursive_input(tmp_path: Path):
    query = """query result:
    let walk:
        recursive union distinct:
            anchor
            step
    from walk
    select vertex
"""

    def emitted(text: str) -> str:
        path = cli.source(tmp_path, text)
        result = cli.run(
            "emit-sql", path.name, "--dialect=postgres", "--format=json", cwd=tmp_path
        )
        assert result.code == 0
        return result.json["artifacts"][0]["sql"]

    assert emitted(query) == emitted("change retire:\n    drop table t\n\n" + query)
