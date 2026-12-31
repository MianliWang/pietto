"""Only emit-change may report SQL for a change, and only for one checked block."""

from contextlib import closing
import hashlib
from pathlib import Path
import re
import sqlite3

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


def check_name(table: str, column: str) -> str:
    """A MySQL Bool CHECK's name: `<table>_chk_<n>`, the table without its
    namespace, n being 100000000 plus the first 7 hex digits of the SHA-256 of
    the column's name; for a table of more than 50 characters, the column's
    first 47 characters and 16 hex digits of the SHA-256 of `table.column`."""
    if len(table) <= 50:
        digest = hashlib.sha256(column.encode()).hexdigest()
        return f"{table}_chk_{100_000_000 + int(digest[:7], 16)}"
    digest = hashlib.sha256(f"{table}.{column}".encode()).hexdigest()
    return f"{column[:47]}_{digest[:16]}"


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
    # Text compares by code point and a Bool holds only 0 or 1 on every target.
    text, check, strict = {
        "postgres": (' COLLATE "C"', "", ""),
        "mysql": (
            " CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin",
            f' CONSTRAINT "{check_name("sales", "active")}" CHECK ("active" IN (0, 1))',
            "",
        ),
        "duckdb": (' COLLATE "C"', "", ""),
        "sqlite": ("", ' CHECK ("active" IN (0, 1))', " STRICT"),
    }[dialect]
    expected = [
        f'CREATE TABLE "app"."sales" ("id" {integer} NOT NULL, "active" {boolean} NOT NULL{check}){strict}',
        f'ALTER TABLE "app"."sales" ADD COLUMN "note" TEXT{text}',
        'ALTER TABLE "app"."sales" RENAME COLUMN "note" TO "memo"',
        f'INSERT INTO "app"."sales" ("id", "active", "memo") VALUES (1, {yes}, NULL)',
        f"""UPDATE "app"."sales" SET "memo" = 'O''Brien', "active" = {no} WHERE "sales"."id" = 1""",
        'DELETE FROM "app"."sales" WHERE "sales"."memo" IS NULL',
        'DROP TABLE "app"."sales"',
    ]
    assert [s["sql"] for s in steps] == [sql.replace('"', quote) for sql in expected]


def test_change_renames_a_mysql_bool_column_through_its_named_check(tmp_path: Path):
    """MySQL refuses to rename a column that a CHECK reads (error 3959), so
    renaming a Bool column that the change declared drops the CHECK by its name
    of at most 64 characters and adds it again in the same statement, also for
    one table name in two namespaces and for a column renamed twice. A column of
    a table that the change did not declare, or a Text column with the name of
    another table's Bool one, keeps the plain rename, and a dropped table takes
    only its own CHECKs with it."""
    long = "t" * 63
    source = f"""change renamed:
    create table {long}:
        {long}: Bool
        label: Text
    alter table {long} add column done: Bool | None
    alter table {long} rename column {long} to closed
    alter table {long} rename column label to title
    alter table {long} rename column done to finished
    drop table {long}
    create table {long}:
        closed: Bool
    alter table {long} rename column closed to open
    alter table other add column flag: Bool | None
    alter table other rename column flag to seen
    alter table other rename column kept to used
    create table app.pairs:
        flag: Bool
    create table crm.pairs:
        flag: Bool
    alter table app.pairs rename column flag to seen
    alter table crm.pairs rename column flag to seen
    create table tickets:
        closed: Bool
    create table notes:
        closed: Text
    drop table notes_old
    alter table notes rename column closed to label
    alter table tickets rename column closed to done
    alter table tickets rename column done to finished
"""
    cli.source(tmp_path, source)

    def emitted(dialect: str) -> list[str]:
        args = ("main.pietto", "--name", "renamed", "--dialect", dialect)
        run = cli.run("emit-change", *args, cwd=tmp_path)
        assert run.code == 0, run.out
        return [step["sql"] for step in run.json["statements"]]

    def check(table: str, column: str) -> str:
        name = check_name(table, column)
        assert len(name) <= 64
        return f"CONSTRAINT `{name}` CHECK (`{column}` IN (0, 1))"

    def rename(qualified: str, old: str, new: str) -> str:
        table = qualified.split(".")[-1]
        target = ".".join(f"`{part}`" for part in qualified.split("."))
        drop = f"DROP CHECK `{check_name(table, old)}`"
        add = f"ADD {check(table, new)}"
        return f"ALTER TABLE {target} {drop}, RENAME COLUMN `{old}` TO `{new}`, {add}"

    text = "TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin"
    t = f"`{long}`"
    assert len(check_name(long, long)) == 64
    pairs = f"(`flag` BOOLEAN NOT NULL {check('pairs', 'flag')})"
    assert emitted("mysql") == [
        f"CREATE TABLE {t} ({t} BOOLEAN NOT NULL {check(long, long)},"
        f" `label` {text} NOT NULL)",
        f"ALTER TABLE {t} ADD COLUMN `done` BOOLEAN {check(long, 'done')}",
        rename(long, long, "closed"),
        f"ALTER TABLE {t} RENAME COLUMN `label` TO `title`",
        rename(long, "done", "finished"),
        f"DROP TABLE {t}",
        f"CREATE TABLE {t} (`closed` BOOLEAN NOT NULL {check(long, 'closed')})",
        rename(long, "closed", "open"),
        f"ALTER TABLE `other` ADD COLUMN `flag` BOOLEAN {check('other', 'flag')}",
        rename("other", "flag", "seen"),
        "ALTER TABLE `other` RENAME COLUMN `kept` TO `used`",
        f"CREATE TABLE `app`.`pairs` {pairs}",
        f"CREATE TABLE `crm`.`pairs` {pairs}",
        rename("app.pairs", "flag", "seen"),
        rename("crm.pairs", "flag", "seen"),
        f"CREATE TABLE `tickets` (`closed` BOOLEAN NOT NULL {check('tickets', 'closed')})",
        f"CREATE TABLE `notes` (`closed` {text} NOT NULL)",
        "DROP TABLE `notes_old`",
        "ALTER TABLE `notes` RENAME COLUMN `closed` TO `label`",
        rename("tickets", "closed", "done"),
        rename("tickets", "done", "finished"),
    ]
    for dialect in ("postgres", "duckdb", "sqlite"):
        renames = [sql for sql in emitted(dialect) if "RENAME" in sql]
        assert len(renames) == 11
        assert all(" CHECK" not in sql for sql in renames), renames


def test_change_names_a_mysql_bool_check_by_its_table_and_a_number(tmp_path: Path):
    """A CHECK name is unique in a MySQL schema (error 3822). `<table>_chk_<n>` is
    the form of MySQL's own names, which both of its table renames carry to the
    new table name: `RENAME TABLE` keeps what follows `_chk_`, and an `ALTER
    TABLE` that also changes the table keeps a number alone, so column names in
    its place all became `<new>_chk_0`. The same create then applies again after
    the table is archived. Two tables never share a name, nor do two columns of
    one table in a change, not even `c17439` and `c24164`, whose own numbers are
    equal. A table of more than 50 characters takes the hashed form,
    whose hash leaves out its namespace too: a name is unique in one schema."""
    wide, wider, named = "b" * 50, "c" * 51, "d" * 51
    source = f"""change names:
    create table events:
        id: Int
        done: Bool
        seen: Bool
    create table a:
        chk_x: Bool
    create table a_chk:
        x: Bool
    create table a_chk_1:
        x: Bool
    create table {wide}:
        flag: Bool
    create table {wider}:
        flag: Bool
    create table app.{named}:
        flag: Bool
    create table pairs:
        c17439: Bool
        c24164: Bool
    alter table pairs add column c9: Bool | None
    alter table pairs rename column c24164 to c24165
    alter table pairs rename column c9 to c24164
    drop table pairs
    create table pairs:
        c24164: Bool
"""
    cli.source(tmp_path, source)
    args = ("main.pietto", "--name", "names", "--dialect", "mysql")
    run = cli.run("emit-change", *args, cwd=tmp_path)
    assert run.code == 0, run.out
    names = [
        re.findall("(?:CONSTRAINT|DROP CHECK) `([^`]*)`", step["sql"])
        for step in run.json["statements"]
    ]
    assert names == [
        ["events_chk_272768976", "events_chk_219572372"],
        [check_name("a", "chk_x")],
        [check_name("a_chk", "x")],
        [check_name("a_chk_1", "x")],
        [check_name(wide, "flag")],
        ["flag_d7985f2172de3f80"],
        [check_name(named, "flag")],
        ["pairs_chk_306692016", "pairs_chk_306692017"],
        [check_name("pairs", "c9")],
        ["pairs_chk_306692017", check_name("pairs", "c24165")],
        [check_name("pairs", "c9"), "pairs_chk_306692017"],
        [],
        ["pairs_chk_306692016"],
    ]
    assert max(len(name) for step in names for name in step) == 64


REVIEWS = ("Review", "review", "REVIEW", "R\u00e9view", "Review ")
TICKETS = (
    """shape Ticket:
    id: Int
    label: Text | None
    closed: Bool

change reviews:
    create table tickets: Ticket
    alter table tickets add column seen: Bool | None
    alter table tickets rename column seen to checked
    alter table tickets add column note: Text | None
"""
    + "".join(
        f"    insert into tickets:\n        id = {i}\n"
        f'        label = "{label}"\n        closed = False\n        note = "{label}"\n'
        for i, label in enumerate(REVIEWS, 1)
    )
    + """    update tickets:
        set closed = True
        where label == "Review"
    delete from tickets:
        where note == "Review"
"""
)


@pytest.mark.parametrize("dialect", ["sqlite", "duckdb"])
def test_change_text_equality_touches_only_the_code_point_equal_row(
    tmp_path: Path, dialect: str
):
    """Text that a change declares compares and orders by code point on every
    target, as Pietto's `==` does: the update and the delete touch "Review" and
    not "review", "REVIEW", "Réview" or "Review ". The same SQL also touched
    the first three on MySQL while the column took the server's collation, and
    the first two on DuckDB while it took the session's `default_collation`."""
    cli.source(tmp_path, TICKETS)
    args = ("main.pietto", "--name", "reviews", "--dialect", dialect)
    run = cli.run("emit-change", *args, cwd=tmp_path)
    assert run.code == 0, run.out
    if dialect == "duckdb":
        duckdb = pytest.importorskip("duckdb", reason="the pinned duckdb runs the SQL")
        connection = duckdb.connect(config={"default_collation": "nocase"})
    else:
        connection = sqlite3.connect(":memory:", isolation_level=None)
    with closing(connection):
        for step in run.json["statements"]:
            connection.execute(step["sql"])
        rows = connection.execute(
            "SELECT id, label, closed FROM tickets ORDER BY label"
        )
        assert rows.fetchall() == [
            (3, "REVIEW", False),
            (5, "Review ", False),
            (4, "R\u00e9view", False),
            (2, "review", False),
        ]
        if dialect == "sqlite":
            # A STRICT table, which the sqlite_file route reads, whose Bool
            # columns, renamed or not, hold only 0 and 1.
            assert connection.execute("PRAGMA table_list(tickets)").fetchone()[5] == 1
            for row in (
                "(6, 'x', 2, NULL, NULL)",
                "(6, 'x', 0, 2, NULL)",
                "('x', 'x', 0, NULL, NULL)",
            ):
                with pytest.raises(sqlite3.IntegrityError):
                    connection.execute(f"INSERT INTO tickets VALUES {row}")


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


ONE = "def one(x: Int) -> Int: return x\n"
IMPORT = 'from "other.pietto" import def one\n\n'


@pytest.mark.parametrize(
    ("other", "main", "code", "places"),
    [
        (
            'from "main.pietto" import def two\n\n'
            "def one(x: Int) -> Int: return two(x)\n\nexport def one\n",
            f"{IMPORT}def two(x: Int) -> Int: return one(x)\n\nexport def two\n\n",
            "PIE-S2703",
            [("main.pietto", 1)],
        ),
        (
            f"{ONE}\nexport def one\nexport def one\n",
            IMPORT,
            "PIE-S2704",
            [("other.pietto", 3)],
        ),
        (ONE, IMPORT, "PIE-S2705", [("other.pietto", 1)]),
        (
            f"{ONE}\nexport def one\n",
            f"{IMPORT}{ONE}\n",
            "PIE-S2706",
            [("main.pietto", 3)],
        ),
        (ONE, IMPORT.replace("other", "missing"), "PIE-S2701", []),
    ],
    ids=["cycle", "exported twice", "private", "bound twice", "no module"],
)
def test_change_project_keeps_the_other_place_of_a_module_error(
    tmp_path: Path, other: str, main: str, code: str, places: list[tuple[str, int]]
):
    """An error in the import of a def stops the project check before its
    semantics. The report still has the diagnostics of `check --project`, with
    the other declaration or import that each one names."""
    root = cli.project(tmp_path, {"main.pietto": main + SOURCE, "other.pietto": other})
    checked = cli.run("check", "--project", ".", "--format", "json", cwd=root)
    emitted = cli.run("emit-change", *PROJECT, "--dialect=postgres", cwd=root)
    assert checked.code == emitted.code == 1
    assert emitted.json["diagnostics"] == checked.json["diagnostics"]
    [diagnostic] = emitted.json["diagnostics"]
    related = [place["location"] for place in diagnostic["related_locations"]]
    assert diagnostic["code"] == code
    assert [(place["path"], place["line"]) for place in related] == places
    assert emitted.json["statements"] == emitted.json["external_tables"] == []


SOURCES = '\n[sources]\ninclude = ["*.pietto"]\n'
PACKAGE = (
    '\n[package]\npath = "."\nnamespace = "example"\nname = "shop"\nversion = "1.0.0"\n'
)


@pytest.mark.parametrize(
    ("version", "tables", "refused"),
    [
        (1, SOURCES, False),
        (2, SOURCES, False),
        (3, PACKAGE, True),
        (4, f"{PACKAGE}\n[capability_environment]\n", True),
    ],
    ids=["1", "2", "3", "4"],
)
def test_change_refuses_a_package_root_and_names_the_way_out(
    tmp_path: Path, version: int, tables: str, refused: bool
):
    """Other project commands read a package root. emit-change does not, and says
    so of itself. The single-file form that it names works for the same module."""
    config = f"schema_version = {version}\n{tables}"
    root = cli.project(tmp_path, {"main.pietto": SOURCE}, config)
    project = cli.run("emit-change", *PROJECT, "--dialect=postgres", cwd=root)
    file = cli.run("emit-change", *FILE, "--dialect=postgres", cwd=root)
    assert file.code == 0 and file.json["statements"]
    if not refused:
        assert project == file
        return
    assert (project.code, project.err) == (2, b"")
    assert project.json["errors"] == [
        {
            "kind": "config_schema",
            "message": "emit-change --project needs schema_version = 1 or 2; this"
            " project is a package root (schema_version = 3 or 4). Run pietto"
            " emit-change FILE on the file that declares the change. If that file"
            " does not check on its own, put the change and any shape it names in a"
            " separate file.",
            "path": "pietto.toml",
        }
    ]
    assert project.json["statements"] == project.json["external_tables"] == []


@pytest.mark.parametrize("version", [4, 5])
def test_change_keeps_the_message_of_another_configuration_error(
    tmp_path: Path, version: int
):
    """Version 4 without its tables, and a version that no command reads."""
    config = f"schema_version = {version}\n"
    root = cli.project(tmp_path, {"main.pietto": SOURCE}, config)
    checked = cli.run("check", "--project", ".", "--format", "json", cwd=root)
    emitted = cli.run("emit-change", *PROJECT, "--dialect=postgres", cwd=root)
    assert checked.code == emitted.code == 2
    assert [error["kind"] for error in emitted.json["errors"]] == ["config_schema"]
    assert emitted.json["errors"] == checked.json["cli_errors"]
    assert "emit-change" not in emitted.json["errors"][0]["message"]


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
