"""`pietto import` reads existing SQL into a Pietto project and says, at its place, what it
cannot convert."""

import _thread
from collections.abc import Callable
import contextlib
from decimal import Decimal
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import threading
import time
from typing import Any

import pytest

import _pietto_cli_public as cli

EXAMPLES = Path(__file__).parents[1] / "examples" / "projects"
DATABASE = {"postgres": "warehouse", "mysql": "app"}
REPORT = (
    "-- Old report\n"
    "SELECT l.order_id, COUNT(*) AS n\n"
    "FROM app.lines AS l\n"
    "WHERE l.qty >= 2\n"
    "GROUP BY l.order_id;\n"
)
NOT_ADMITTED = ("PIE-M1002", "sql_construct_not_admitted")


def example(dialect: str) -> Any:
    return json.loads((EXAMPLES / dialect / "contract.json").read_bytes())


def add_source(contract: Any, name: str, position: int, **field: object) -> None:
    """A copy of the contract's first source, named `name`; `field` changes its first field."""
    source = json.loads(json.dumps(contract["sources"][0]))
    source["selector"]["name"] = source["relation"]["name"] = name
    source["fields"][0].update(field)
    contract["sources"].insert(position, source)


def add_decimal(
    contract: Any, name: str, precision: int, scale: int, nullable: bool = True
) -> None:
    kind = {
        "postgres": "pg_numeric",
        "mysql": "my_decimal",
        "duckdb": "arrow_decimal128",
    }[contract["target"]["family"]]
    fields = contract["sources"][0]["fields"]
    size = {"precision": precision, "scale": scale}
    fields.append(
        {
            "ordinal": len(fields),
            "name": name,
            "column": name,
            "representation": {
                "storage": {"kind": kind, **size},
                "domain": {"kind": "decimal", **size},
                "nullable": nullable,
            },
        }
    )


class Space:
    """A directory with `report.sql` and `contract.json`; conversions go to `converted`."""

    def __init__(
        self,
        root: Path,
        dialect: str,
        contract: Any = None,
        *,
        source: str | None = None,
    ) -> None:
        self.root = root
        self.dialect = dialect
        self.source = source or dialect
        self.contract = example(dialect) if contract is None else contract

    @property
    def output(self) -> Path:
        return self.root / "converted"

    def run(self, sql: str, *options: str, database: str | None = "") -> cli.Run:
        (self.root / "report.sql").write_bytes(sql.encode())
        (self.root / "contract.json").write_text(json.dumps(self.contract), "utf-8")
        named = DATABASE.get(self.dialect) if database == "" else database
        return cli.run(
            *("import", "convert", "report.sql", "--dialect", self.source),
            *("--emission-contract", "contract.json"),
            *("--name", "report", "--output", "converted"),
            *(() if named is None else ("--database", named)),
            *options,
            cwd=self.root,
        )

    def refusal(self, sql: str, *options: str) -> Any:
        """The one diagnostic of a refused statement; nothing is written."""
        run = self.run(sql, "--format", "json", *options)
        assert (run.code, run.err) == (1, b""), (sql, run.text)
        assert (run.json["ok"], run.json["errors"]) == (False, [])
        found = run.json["diagnostics"][0]
        assert found["path"] == "report.sql" and found["severity"] == "error"
        assert found["message"] and found["suggestion"] and found["construct"]
        lines = sql.split("\n")
        assert 1 <= found["line"] <= found["end_line"] <= len(lines)
        assert 1 <= found["column"] <= len(lines[found["line"] - 1]) + 1
        assert not self.output.exists()
        return found

    def refuses(self, sql: str, construct: str, code: str = NOT_ADMITTED[0]) -> None:
        found = self.refusal(sql)
        assert (found["construct"], found["code"]) == (construct, code), (sql, found)

    def input_error(self, sql: str, kind: str, part: str, *options: str) -> None:
        run = self.run(sql, "--format", "json", *options)
        assert (run.code, run.err, run.json["diagnostics"]) == (2, b"", []), run.text
        [error] = run.json["errors"]
        assert error["kind"] == kind and part in error["message"], error
        assert not self.output.exists()

    def converts(self, sql: str, *labels: str, options: tuple[str, ...] = ()) -> Any:
        """Converts, checks the project with other commands and returns `review.json`."""
        run = self.run(sql, "--format", "json", *options)
        assert (run.code, run.err) == (0, b""), (sql, run.text)
        assert run.json["ok"] and run.json["emission"] == "VERIFIED"
        names = "contract.json generated.sql main.pietto original.sql pietto.toml review.json".split()
        if self.source == "tsql":
            assert run.json["source_dialect"] == self.source
            assert run.json["target_dialect"] == self.dialect
            assert run.json["intermediate"] == "normalized.sql"
            assert (run.json["review"], run.json["equivalence"]) == (
                "pending",
                "unknown",
            )
            names.append("normalized.sql")
        assert sorted(os.listdir(self.output)) == sorted(names)
        assert cli.run("check", "--project", self.output).code == 0
        emitted = cli.run(
            *("emit-sql", "--project", self.output, "--module", "main.pietto"),
            *("--kind", "query", "--name", "report", "--dialect", self.dialect),
            *("--emission-contract", "contract.json", "--format", "json"),
        ).json
        assert emitted["status"] == "VERIFIED"
        assert emitted["sql"].encode() == self.bytes("generated.sql")
        assert self.bytes("original.sql") == sql.encode()
        assert self.bytes("contract.json") == (self.root / "contract.json").read_bytes()
        document = json.loads(self.bytes("review.json"))
        review = document["target_review"] if self.source == "tsql" else document
        assert review["target"] == emitted["target"]
        assert (review["check"], review["emission"]) == ("passed", "VERIFIED")
        assert (review["review"], review["equivalence"]) == ("pending", "unknown")
        assert [column["label"] for column in review["columns"]] == list(labels)
        assert [
            (column["type"], column["nullable"]) for column in review["columns"]
        ] == [
            (column["logical_type"], column["nullable"])
            for column in emitted["columns"]
        ]
        return document

    def bytes(self, name: str) -> bytes:
        return (self.output / name).read_bytes()

    def program(self) -> str:
        """The converted module; the directory is removed for the next conversion."""
        text = self.bytes("main.pietto").decode()
        for path in self.output.iterdir():
            path.unlink()
        self.output.rmdir()
        return text


@pytest.mark.parametrize(
    ("dialect", "table", "column"),
    [
        ("postgres", "[app].[lines]", "[order_id]"),
        ("mysql", "[app].[entries]", "[seq]"),
        ("duckdb", "[visits]", "[wait_minutes]"),
        ("sqlite", "[events]", "[id]"),
    ],
)
def test_tsql_review_distinguishes_the_source_from_the_checked_target(
    tmp_path: Path, dialect: str, table: str, column: str
) -> None:
    space = Space(tmp_path, dialect, source="tsql")
    sql = (
        "\ufeff-- 旧报表\r\n"
        f"SELECT {column} AS [item], COUNT_BIG(*) AS [n] FROM {table}\r\n"
        f"WHERE {column} >= 183759 OR {column} IS NULL\r\n"
        f"GROUP BY {column} ORDER BY [item];\r\nGO -- end\r\n"
    )
    review = space.converts(sql, "item", "n", options=("--target", dialect))
    assert review["format"] == "pietto.import.tsql.v1"
    assert (review["source_dialect"], review["target_dialect"]) == ("tsql", dialect)
    assert review["review"] == "pending"
    for key in ("source_execution", "target_execution", "equivalence", "policy"):
        assert review[key] == "unknown"
    for key, path in [
        ("original", "original.sql"),
        ("normalized", "normalized.sql"),
        ("pietto", "main.pietto"),
        ("generated", "generated.sql"),
    ]:
        assert review[key + "_sha256"] == sha256(space.bytes(path)).hexdigest()
    assert review["change_source"] == "original.sql"
    assert review["certificate_source"] == "normalized.sql"
    checked = review["target_review"]
    assert checked["source"]["sql_sha256"] == review["normalized_sha256"]
    assert checked["generated_sha256"] == review["generated_sha256"]
    assert checked["outline"] is None
    assert b"183759" not in space.bytes("review.json")
    [count] = [c for c in review["changes"] if c["rule"] == "count_big"]
    line, start = count["sql"]["start"]
    assert line == 2 and sql.splitlines()[line - 1][start - 1 :].startswith("COUNT_BIG")
    assert b"COUNT_BIG" not in space.bytes("normalized.sql")


def test_tsql_counts_preserve_null_order_and_duplicates_on_sqlite(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "sqlite", source="tsql")
    space.contract["sources"][0]["fields"][0]["representation"]["nullable"] = True
    sql = (
        "\ufeffSELECT [id], COUNT_BIG(*) AS [n] FROM [events] "
        "GROUP BY [id] ORDER BY [id]"
    )
    review = space.converts(sql, "id", "n", options=("--target", "sqlite"))
    [count] = [c for c in review["changes"] if c["rule"] == "count_big"]
    assert count["sql"]["start"] == [
        1,
        sql.removeprefix("\ufeff").index("COUNT_BIG") + 1,
    ]
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE events (id INTEGER, occurred_at TEXT)")
        db.executemany(
            "INSERT INTO events VALUES (?, '2026-01-01 00:00:00.000000')",
            [(4,), (None,), (4,), (-2,), (None,), (4,)],
        )
        for path in ("normalized.sql", "generated.sql"):
            rows = db.execute(space.bytes(path).decode())
            assert [col[0] for col in rows.description] == ["id", "n"]
            assert rows.fetchall() == [(None, 2), (-2, 1), (4, 3)]


SIDES = "SELECT a.id, b.id AS m FROM events AS a {} JOIN events AS b ON a.id = b.id AND b.id > 1 ORDER BY a.id, b.id"


@pytest.mark.parametrize(
    ("source", "sql", "rows"),
    [
        *(
            (source, SIDES.format(side), rows)
            for source in ("sqlite", "tsql")
            for side, rows in [
                ("LEFT", [(1, None), (2, 2), (3, 3)]),
                ("RIGHT", [(None, 1), (2, 2), (3, 3)]),
                ("FULL", [(None, 1), (1, None), (2, 2), (3, 3)]),
            ]
        ),
        # A row that the JOIN pads counts nothing, though the column is NOT NULL.
        (
            "sqlite",
            "SELECT b.id, count(a.id) AS m FROM events AS a RIGHT JOIN events AS b "
            "ON a.id = b.id AND b.id > 1 GROUP BY b.id ORDER BY b.id",
            [(1, 0), (2, 1), (3, 1)],
        ),
        ("tsql", "SELECT id FROM events WHERE id NOT IN (1) ORDER BY id", [(2,), (3,)]),
        (
            "tsql",
            "SELECT id FROM events WHERE id BETWEEN 1 AND 2 ORDER BY id",
            [(1,), (2,)],
        ),
        ("tsql", "SELECT id FROM events WHERE id NOT BETWEEN 1 AND 2", [(3,)]),
        ("tsql", "SELECT MIN(id) AS id, MAX(id) AS m FROM events", [(1, 3)]),
    ],
)
def test_a_form_keeps_its_rows(
    tmp_path: Path, source: str, sql: str, rows: list[tuple[int | None, ...]]
) -> None:
    space = Space(tmp_path, "sqlite", source=source)
    schema = "CREATE TABLE events (id INTEGER PRIMARY KEY, occurred_at TEXT NOT NULL);"
    (tmp_path / "schema.sql").write_text(schema, "utf-8")
    target = ("--target", "sqlite") if source == "tsql" else ()
    labels = ("id", "m")[: len(rows[0])]
    space.converts(sql, *labels, options=("--from", "schema.sql", *target))
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        db.execute(schema)
        db.executemany(
            "INSERT INTO events VALUES (?, '2026-01-01 00:00:00.000000')",
            [(1,), (2,), (3,)],
        )
        generated = space.bytes("generated.sql").decode()
        assert db.execute(generated).fetchall() == rows


def test_a_tsql_inventory_locates_every_batch_without_echoing_sql(
    tmp_path: Path,
) -> None:
    path = tmp_path / "legacy.sql"
    path.write_bytes(
        b"\xef\xbb\xbfSET NOCOUNT ON\r\nGO\r\n"
        b"SELECT 'private\r\nGO\r\nnote' AS [title]\r\nGO\r\n"
        b"SELECT [qty] INTO [copy] FROM [app].[lines]\r\nGO\r\n"
        b"SELECT [qty] FROM [app].[lines]\r\nSELECT 1 AS n\r\nGO\r\n"
        b"-- private\r\n"
    )
    run = cli.run("import", "scan", path, "--dialect", "tsql", "--format", "json")
    assert (run.code, run.err) == (0, b"")
    assert b"private" not in run.out and b"[copy]" not in run.out
    [file] = run.json["files"]
    assert (file["status"], file["queries"]) == ("sql_not_query", None)
    assert file["sha256"] == sha256(path.read_bytes()).hexdigest()
    assert [
        (b["ordinal"], b["start_line"], b["end_line"], b["status"], b["construct"])
        for b in file["batches"]
    ] == [
        (1, 1, 1, "sql_not_query", "session statement"),
        (2, 3, 5, "parsed_unbound", None),
        (3, 7, 7, "sql_not_query", "SELECT INTO"),
        (4, 9, 10, "sql_multiple", None),
        (5, 12, 12, "sql_empty", None),
    ]
    assert [b["queries"] for b in file["batches"]] == [None, 1, None, 2, 0]


def test_a_tsql_scan_stops_past_its_batches(tmp_path: Path) -> None:
    # The scan refuses a PRINT before it starts a parser.
    for name in range(156):
        (tmp_path / f"{name}.sql").write_text("PRINT 1\nGO\n" * 128, "utf-8")
    last = tmp_path / "last.sql"
    last.write_text("PRINT 1\nGO\n" * 32, "utf-8")
    scan = ("import", "scan", tmp_path, "--dialect", "tsql", "--format", "json")
    run = cli.run(*scan)
    assert run.code == 0, run.text[:400]
    assert sum(len(file["batches"]) for file in run.json["files"]) == 20_000
    last.write_text("PRINT 1\nGO\n" * 33, "utf-8")
    run = cli.run(*scan)
    [error] = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "input_path")
    assert "more than 20000 T-SQL batches" in error["message"]


@pytest.mark.skipif(sys.platform != "linux", reason="the page is for a Linux shell")
def test_the_tsql_example_page_runs_as_it_says(tmp_path: Path) -> None:
    root = EXAMPLES.parents[1]
    page = (root / "examples/import/tsql/README.md").read_text("utf-8")
    blocks = re.findall(r"^```sh\n(.*?)^```$", page, re.MULTILINE | re.DOTALL)
    commands = os.pathsep.join([os.path.dirname(sys.executable), os.environ["PATH"]])
    done = subprocess.run(
        ["bash", "-eu", "-c", "".join(blocks)],
        cwd=root,
        env={**os.environ, "PATH": commands, "TMPDIR": os.fspath(tmp_path)},
        capture_output=True,
        text=True,
    )
    assert blocks and done.returncode == 0, done.stdout + done.stderr
    # The page's own `test` commands check the refused report and the missing row.
    assert "only in A: order_id=7101" in done.stdout
    assert done.stdout.endswith("equal: 3 rows\n")


def test_tsql_conversion_requires_one_read_only_report_and_a_target(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres", source="tsql")
    target = ("--target", "postgres")
    sql = "SELECT [qty] FROM [app].[lines]"
    space.input_error(sql, "usage", "--target")
    space.input_error(
        sql, "emission_contract_read", "no emission contract", "--target", "mysql"
    )
    for banned in [
        ("--draft",),
        ("--parameter-types", "int8"),
        ("--project", "."),
        ("--module", "other.pietto"),
    ]:
        space.input_error(sql, "usage", banned[0], *target, *banned)
    Space(tmp_path, "postgres").input_error(REPORT, "usage", "--dialect tsql", *target)
    for statement, part, line in [
        (sql + "\nGO\nDELETE FROM app.lines", "second batch", 3),
        (sql + "\nSELECT [order_id] FROM [app].[lines]", "second statement", 2),
        (sql + "\nOPTION (MAXDOP 1)", "query hint", 2),
        (sql + "\nGO 2\n", "GO arguments", 2),
        (sql + ";\nEXEC MakeReport", "EXECUTE", 2),
        (sql + ";\nUPDATE app.lines SET qty = 3", "DML", 2),
        ("SELECT qty INTO backup FROM app.lines", "SELECT INTO", 1),
        ("SELECT TOP (1) WITH TIES qty FROM app.lines ORDER BY qty", "TOP", 1),
    ]:
        diagnostic = space.refusal(statement, *target)
        assert (diagnostic["construct"], diagnostic["line"]) == (part, line)


def test_tsql_distinguishes_case_collisions_from_missing_columns(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres", source="tsql")
    fields = space.contract["sources"][0]["fields"]
    target = ("--target", "postgres")
    sql = "SELECT l.[Key] FROM app.lines AS l"
    assert space.refusal(sql, *target)["detail"] == "sql_column_missing"
    for left, right in [("Key", "KEY"), ("KEY", "Key")]:
        fields[0]["column"], fields[1]["column"] = left, right
        found = space.refusal(sql, *target)
        assert (found["code"], found["detail"]) == ("PIE-M1003", "sql_column_conflict")
        assert "collation" in found["suggestion"]
    found = space.refusal("SELECT L.[unit_cents] FROM app.lines AS l", *target)
    assert (found["detail"], found["column"]) == ("sql_table_missing", 8)
    assert "same letters" in found["suggestion"]
    for name in ("level", '"unit_cents"'):
        found = space.refusal(f"SELECT {name} FROM app.lines", *target)
        assert (found["construct"], found["column"]) == ("identifier", 8)
        assert "in brackets, as in [level]" in found["suggestion"]


def test_tsql_top_needs_a_proven_order_on_the_target(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres", source="tsql")
    sql = (
        "-- old report\nSELECT TOP (1) [order_id], [qty]\n"
        "FROM [app].[lines] ORDER BY [order_id]"
    )
    target = ("--target", "postgres")
    run = space.run(sql, *target, "--format", "json")
    assert run.code == 1 and not space.output.exists(), run.text
    [finding] = run.json["diagnostics"]
    assert finding["code"] == "PIE-S2389"
    assert finding["path"] == "normalized.sql" and finding["line"] == 1
    assert finding["message"].startswith(
        "Checking normalized.sql for postgres after T-SQL normalization, "
        'at `"order_id"`. '
    )
    total = "SELECT SUM(DISTINCT [qty]) AS [n] FROM [app].[lines]"
    [finding] = space.run(total, *target, "--format", "json").json["diagnostics"]
    assert finding["path"] == "normalized.sql"
    assert ', at `SUM(DISTINCT "qty")`. ' in finding["message"]
    schema = tmp_path / "table.sql"
    options = (*target, "--from", schema.name)
    key = "order_id bigint PRIMARY KEY"
    values = ", qty bigint NOT NULL, unit_cents bigint NOT NULL"
    for columns in [
        key,
        "order_id text PRIMARY KEY" + values,
        key + values.replace("qty bigint", "qty text"),
        key + values.replace("qty bigint NOT NULL", "qty bigint"),
    ]:
        schema.write_text(f"CREATE TABLE app.lines ({columns});", "utf-8")
        space.input_error(sql, "emission_contract_read", "--from", *options)
    schema.write_text(f"CREATE TABLE app.lines ({key}{values});", "utf-8")
    review = space.converts(sql, "order_id", "qty", options=options)
    assert "top_limit" in [c["rule"] for c in review["changes"]]
    assert set(review["assumptions"].values()) == {"unverified"}
    assert {"source_bindings", "source_keys"} <= set(review["assumptions"])
    assert b"NULLS FIRST LIMIT 1" in space.bytes("normalized.sql")
    assert b"unique(order_id)" in space.bytes("main.pietto")


def test_import_only_uses_keys_fully_mapped_in_the_same_schema(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    schema = tmp_path / "schema.sql"
    options = ("--from", schema.name)
    sql = "SELECT order_id, qty FROM app.lines"
    schema.write_text("CREATE TABLE app.lines (order_id bigint PRIMARY KEY);", "utf-8")
    space.input_error(sql, "emission_contract_read", "--from", *options)
    schema.write_text(
        "CREATE TABLE app.lines (order_id bigint NOT NULL, qty bigint NOT NULL, other bigint NOT NULL, "
        "PRIMARY KEY (order_id, other));",
        "utf-8",
    )
    space.converts(sql, "order_id", "qty", options=options)
    assert "unique(" not in space.program()
    found = space.refusal(sql + " ORDER BY order_id LIMIT 1", *options)
    assert found["code"] == "PIE-S2389"


def test_a_key_needs_the_storage_and_the_not_null_of_the_contract(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres")
    schema = tmp_path / "schema.sql"
    options = ("--from", schema.name)
    sql = "SELECT order_id, qty FROM app.lines"
    for columns, part in [
        ("order_id text PRIMARY KEY, qty bigint NOT NULL", "field order_id"),
        ("order_id bigint PRIMARY KEY, qty bigint", "field qty"),
    ]:
        text = f"CREATE TABLE app.lines ({columns}, unit_cents bigint NOT NULL);"
        schema.write_text(text, "utf-8")
        space.input_error(sql, "emission_contract_read", part, *options)
    # The type of a column outside the keys stays the user's to check.
    schema.write_text(
        "CREATE TABLE app.lines (order_id bigint PRIMARY KEY, qty text NOT NULL, "
        "unit_cents bigint NOT NULL);",
        "utf-8",
    )
    space.converts(sql, "order_id", "qty", options=options)
    assert "unique(order_id)" in space.program()


@pytest.mark.parametrize("labels", ["'ok', 'sad'", "'sad', 'ok', 'new'"])
def test_a_key_of_an_enum_needs_the_labels_of_the_contract(
    tmp_path: Path, labels: str
) -> None:
    space = Space(tmp_path, "postgres")
    field = space.contract["sources"][0]["fields"][0]["representation"]
    field["storage"] = {"kind": "pg_enum", "schema": "app", "name": "mood"}
    field["domain"] = {"kind": "enum", "labels": ["sad", "ok"]}
    schema = tmp_path / "schema.sql"
    options = ("--from", schema.name)
    table = (
        "CREATE TABLE app.lines (order_id app.mood PRIMARY KEY, qty bigint NOT NULL, "
        "unit_cents bigint NOT NULL);"
    )
    sql = "SELECT order_id, qty FROM app.lines"
    mood = "CREATE TYPE app.mood AS ENUM ('sad', 'ok');\n"
    schema.write_text(mood + table, "utf-8")
    space.converts(sql, "order_id", "qty", options=options)
    space.program()
    mood = f"CREATE TYPE app.mood AS ENUM ({labels});\n"
    schema.write_text(mood + table, "utf-8")
    space.input_error(sql, "emission_contract_read", "field order_id", *options)


@pytest.mark.parametrize(
    ("column", "index"),
    [
        ("", "CREATE INDEX recent ON events (occurred_at) WHERE id > 100;"),
        ("", "CREATE UNIQUE INDEX late ON events (occurred_at) WHERE id > 100;"),
        ("", "CREATE UNIQUE INDEX days ON events (substr(occurred_at, 1, 10));"),
        (", day TEXT AS (substr(occurred_at, 1, 10))", ""),
    ],
)
@pytest.mark.parametrize("source", ["sqlite", "tsql"])
def test_a_sqlite_table_keeps_its_key_beside_what_proves_none(
    tmp_path: Path, source: str, column: str, index: str
) -> None:
    space = Space(tmp_path, "sqlite", source=source)
    schema = tmp_path / "schema.sql"
    schema.write_text(
        "CREATE TABLE events (id INTEGER PRIMARY KEY, occurred_at TEXT NOT NULL"
        f"{column});\n{index}\n",
        "utf-8",
    )
    options = ("--from", schema.name)
    sql = "SELECT id FROM events ORDER BY id LIMIT 1"
    if source == "tsql":
        options += ("--target", "sqlite")
        sql = "SELECT TOP (1) id FROM events ORDER BY id"
    space.converts(sql, "id", options=options)
    assert space.program().count("unique(") == 1


@pytest.mark.parametrize("source", ["duckdb", "tsql"])
def test_a_duckdb_key_can_register_in_a_wider_type(tmp_path: Path, source: str) -> None:
    """The contract describes the Arrow column, and the file the table in the database."""
    space = Space(tmp_path, "duckdb", source=source)
    [key] = space.contract["sources"][0]["fields"]
    number = key["representation"]
    number["nullable"] = False
    text: Any = {
        "storage": {"kind": "arrow_string"},
        "nullable": False,
        "domain": {
            **{"kind": "text", "max_characters": 36, "encoding": "UTF8"},
            **{"collation": "C", "padding": "NO PAD"},
        },
    }
    uuid: Any = {
        "storage": {"kind": "arrow_uuid_fixed_size_binary_16"},
        "nullable": False,
        "domain": {"kind": "uuid", "encoding": "standard_bytes"},
    }
    schema = tmp_path / "schema.sql"
    options = ("--from", schema.name)
    options += ("--target", "duckdb") if source == "tsql" else ()
    sql = "SELECT wait_minutes FROM visits"
    for declared, representation in [
        *((name, number) for name in ("BIGINT", "INTEGER", "smallint", "TINYINT")),
        *(("UUID", held) for held in (text, uuid)),
    ]:
        key["representation"] = representation
        schema.write_text(
            f"CREATE TABLE visits (wait_minutes {declared} PRIMARY KEY);", "utf-8"
        )
        space.converts(sql, "wait_minutes", options=options)
        assert "unique(wait_minutes)" in space.program()
    for declared, representation in [
        *((name, number) for name in ("VARCHAR", "HUGEINT", "UBIGINT")),
        ("INTEGER", text),
    ]:
        key["representation"] = representation
        schema.write_text(
            f"CREATE TABLE visits (wait_minutes {declared} PRIMARY KEY);", "utf-8"
        )
        space.input_error(sql, "emission_contract_read", "field wait_minutes", *options)


def test_the_group_names_its_four_subcommands() -> None:
    alone = cli.run("import")
    assert (alone.code, alone.out) == (2, b"")
    assert alone.err.decode().endswith(
        "pietto import: error: the following arguments are required: "
        "{scan,convert,dbt,compare-contracts,compare-results}\n"
    )


@pytest.mark.parametrize(
    ("dialect", "sql", "labels"),
    [
        ("postgres", REPORT, ["order_id", "n"]),
        (
            "mysql",
            "SELECT e.seq, e.delta_cents AS amount FROM app.entries AS e",
            ["seq", "amount"],
        ),
        ("duckdb", "SELECT wait_minutes AS minutes FROM visits", ["minutes"]),
        ("sqlite", "SELECT id, occurred_at FROM main.events", ["id", "occurred_at"]),
    ],
)
def test_a_converted_report_is_a_project_that_checks_and_emits(
    tmp_path: Path, dialect: str, sql: str, labels: list[str]
) -> None:
    space = Space(tmp_path, dialect)
    if dialect != "postgres":
        for suffix, construct in {
            " LIMIT ALL": "token",
            " LIMIT 3 OFFSET 1": "LIMIT",
            " ORDER BY 1 % 2": "operator",
        }.items():
            found = space.refusal(sql + suffix)
            assert (found["code"], found["detail"]) == NOT_ADMITTED
            assert found["construct"] == construct, found
            assert found["column"] > len(sql) + 1
    review = space.converts(sql, *labels)
    assert review["target"]["family"] == dialect
    text = space.run(sql)
    assert (text.code, text.out) == (2, b"")
    assert text.err.startswith(b"pietto import convert: error: output_path: ")
    space.program()
    text = space.run(sql)
    assert (text.code, text.err) == (0, b"")
    assert text.out.startswith(b"Wrote Pietto project converted: query report, VERI")
    assert b"quotient_places" not in text.out


@pytest.mark.parametrize(
    ("sql", "code", "detail", "construct", "place"),
    [
        ("SELECT * FROM app.lines", *NOT_ADMITTED, "SELECT *", (1, 8, 1, 9)),
        (
            "SELECT order_id\nFROM app.lines\nWHERE qty >= 2 AND qty LIKE 'a%'",
            *NOT_ADMITTED,
            "LIKE",
            (3, 20, 3, 33),
        ),
        (
            # A column counts characters, not bytes.
            "SELECT qty /* größer */, qty % 1 AS more FROM app.lines",
            *NOT_ADMITTED,
            "operator",
            (1, 26, 1, 33),
        ),
        (
            "SELECT lines.qty\nFROM app.lines JOIN app.lines ON 1 = 1",
            *NOT_ADMITTED,
            "table",
            (2, 21, 2, 30),
        ),
        (
            "SELECT order_id FROM app.orders",
            "PIE-M1003",
            "sql_table_missing",
            "table",
            (1, 22, 1, 32),
        ),
        (
            "SELECT price FROM app.lines",
            "PIE-M1003",
            "sql_column_missing",
            "column",
            (1, 8, 1, 13),
        ),
        (
            "SELECT qty FROM app.lines WHERE qty > 9223372036854775808",
            "PIE-M1004",
            "sql_literal_out_of_range",
            "literal",
            (1, 39, 1, 58),
        ),
        (
            "SELECT qty FROM app.lines WHERE qty >",
            "PIE-M1001",
            "sql_parse_failed",
            "SQL text",
            (1, 38, 1, 38),
        ),
        (
            "SELECT qty FROM app.lines WHERE " + "qty > 1 AND " * 520 + "qty > 1",
            "PIE-M1002",
            "sql_text_limit_exceeded",
            "more than 2048 tokens",
            (1, 6157, 1, 6158),
        ),
    ],
)
def test_a_refusal_names_the_construct_and_its_place(
    tmp_path: Path,
    sql: str,
    code: str,
    detail: str,
    construct: str,
    place: tuple[int, int, int, int],
) -> None:
    space = Space(tmp_path, "postgres")
    found = space.refusal(sql)
    assert (found["code"], found["detail"], found["construct"]) == (
        code,
        detail,
        construct,
    )
    keys = ("line", "column", "end_line", "end_column")
    assert tuple(found[key] for key in keys) == place
    text = space.run(sql)
    first, hint = text.err.decode().splitlines()
    assert (text.code, text.out) == (1, b"")
    assert first == f"report.sql:{place[0]}:{place[1]} {code} error: {found['message']}"
    assert hint == f"hint: {found['suggestion']}"


def test_a_refusal_of_the_target_keeps_its_code_at_the_sql(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    sql = (
        "SELECT b.qty AS k,\n       COUNT(a.order_id) AS n\nFROM app.lines a\n"
        "LEFT JOIN app.lines b ON a.order_id = b.order_id\nGROUP BY 1"
    )
    found = space.refusal(sql.replace("COUNT(a.", "COUNT(b."))
    assert (found["code"], found["detail"]) == ("PIE-S2333", None)
    assert (found["line"], found["construct"]) == (2, "function call")
    for way in ("--from", "--draft"):
        assert way in found["suggestion"]
    space.converts(sql, "k", "n")
    assert "n = count()" in space.program()


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "duckdb", "sqlite"))
@pytest.mark.parametrize("value", ("sum(1)", "sum(1.50)", "coalesce(sum(0), 0)"))
def test_a_sum_of_a_number_is_refused_by_the_name_that_the_compiler_gives_it(
    tmp_path: Path, dialect: str, value: str
) -> None:
    """The converted text passes the importer's own check, whose failure is `PIE-M1009`."""
    space = Space(tmp_path, dialect)
    relation = space.contract["sources"][0]["relation"]
    parts = [relation["name"]]
    if dialect in ("postgres", "mysql"):
        parts.insert(0, relation["namespace"])
    space.refuses(
        f"SELECT {value} AS n FROM {'.'.join(parts)}", "function call", "PIE-S2315"
    )


def test_a_hint_is_about_the_statement(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    add_source(space.contract, "extras", 0)
    joined = "FROM app.lines a JOIN app.extras b ON a.order_id = b.order_id"
    one = space.refusal(f"SELECT COUNT(*) AS n {joined} ORDER BY COUNT(*)")
    assert (one["construct"], one["code"]) == ("ORDER BY item", "PIE-S2333")
    assert "key" not in one["suggestion"]
    # An EXISTS after the groups, and the way that the hint names.
    exists = "EXISTS (SELECT 1 FROM app.extras b WHERE b.order_id = a.order_id)"
    groups = "SELECT order_id, count(*) AS n FROM app.lines {}GROUP BY order_id"
    after = space.refusal(f"{groups.format('a ')} HAVING {exists}")
    assert (after["construct"], after["code"]) == ("EXISTS", "PIE-S2334")
    assert "as a derived table" in after["suggestion"]
    rows = f"SELECT order_id, n FROM ({groups.format('')}) a WHERE {exists}"
    space.converts(rows, "order_id", "n")


def test_a_hint_names_the_form_that_converts(tmp_path: Path) -> None:
    report = "SELECT COUNT({}) {} AS n FROM app.lines"
    space = Space(tmp_path, "postgres")
    found = space.refusal(report.format("*", "FILTER (WHERE qty > 0)"))
    assert found["construct"] == "FILTER"
    assert "COUNT(CASE WHEN qty > 0 THEN 1 END)" in found["suggestion"]
    space.converts(report.format("CASE WHEN qty > 0 THEN 1 END", ""), "n")
    space.program()
    space = Space(tmp_path, "postgres", source="tsql")
    target = ("--target", "postgres")
    found = space.refusal("SELECT total = qty FROM app.lines", *target)
    assert (found["construct"], found["column"]) == ("label before its value", 8)
    assert "qty AS total" in found["suggestion"]
    space.converts("SELECT qty AS total FROM app.lines", "total", options=target)


def test_an_exists_stands_beside_another_subquery(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    add_source(space.contract, "extras", 0)
    exists = "EXISTS (SELECT 1 FROM app.extras b WHERE b.order_id = a.order_id)"
    mean = "(SELECT AVG(qty) FROM app.lines)"
    space.converts(
        f"SELECT order_id FROM app.lines a WHERE {exists} AND qty > {mean}", "order_id"
    )
    assert "\ntable one_row:\n" in space.program()


def test_an_order_by_reads_an_output_by_the_name_that_the_server_gives_it(
    tmp_path: Path,
) -> None:
    """PostgreSQL names a CASE after its ELSE, and MySQL after its text."""
    case = "CASE WHEN order_id > 2 THEN 0 ELSE qty END"
    rows = f"SELECT order_id, {case} FROM app.lines ORDER BY qty"
    postgres = Space(tmp_path, "postgres")
    postgres.converts(rows.replace("BY qty", "BY order_id"), "order_id", "qty")
    assert "qty = 0 if order_id > 2 else qty" in postgres.program()
    # A field of that name leaves the output another one where the order needs the two apart.
    for key, read in (
        ("qty", "column_2"),
        ("2", "column_2"),
        ("lines.qty", "qty"),
        ("qty + 1", "qty + 1"),
    ):
        postgres.converts(rows.replace("BY qty", f"BY {key}"), "order_id", "column_2")
        assert f"order by {read}\n" in postgres.program()
    mysql = Space(tmp_path, "mysql")
    for old, new in (("order_id", "seq"), ("qty", "delta_cents"), ("lines", "entries")):
        rows = rows.replace(old, new)
    mysql.converts(rows, "seq", "column_2")
    assert "order by delta_cents" in mysql.program()


def test_a_column_that_the_contract_leaves_out_is_no_other_column(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres")
    add_source(space.contract, "orders", 1)
    space.contract["sources"][1]["fields"][0] |= {"name": "status", "column": "status"}
    exists = (
        "SELECT o.qty FROM app.orders AS o WHERE EXISTS"
        " (SELECT 1 FROM app.lines AS l WHERE l.qty = o.qty AND status = 1)"
    )
    label = (
        "SELECT l.qty + 1 AS status, count(*) AS n FROM app.lines AS l"
        " GROUP BY l.qty, status"
    )
    dump = (
        "CREATE TABLE app.orders (status bigint, qty bigint, unit_cents bigint);\n"
        "CREATE TABLE app.lines (order_id bigint, qty bigint, unit_cents bigint{});\n"
    )
    schema = tmp_path / "schema.sql"
    for sql in (exists, exists.replace("WHERE EXISTS", "WHERE NOT EXISTS"), label):
        found = space.refusal(sql)
        assert (found["code"], found["detail"]) == ("PIE-M1003", "sql_column_missing")
        assert "may have a column of this name" in found["message"]
        schema.write_text(dump.format(", status text"), "utf-8")
        found = space.refusal(sql, "--from", str(schema))
        assert "its source lines has no field for it" in found["message"]
        assert found["suggestion"] == "add the column to the contract"
        schema.write_text(dump.format(""), "utf-8")
        run = space.run(sql, "--from", str(schema))
        assert run.code == 0, run.text
        shutil.rmtree(space.output)
    space.converts(exists.replace("AND status", "AND o.status"), "qty")


@pytest.mark.parametrize(
    ("dialect", "subquery", "rows"),
    [
        # A part of the JSON column `o`, which the contract leaves out.
        ("duckdb", "SELECT 1 FROM lines AS l WHERE o.n = 1", [(1,), (2,)]),
        # The row of the table `n`, which is never NULL.
        ("duckdb", "SELECT 1 FROM lines AS n WHERE n IS NULL", []),
        *(
            (dialect, "SELECT 2 AS n FROM lines AS l WHERE n = 1", [])
            for dialect in ("duckdb", "sqlite")
        ),
    ],
)
def test_a_name_that_an_exists_reads_is_no_column_of_the_query_around_it(
    tmp_path: Path, dialect: str, subquery: str, rows: list[tuple[int]]
) -> None:
    space = Space(tmp_path, dialect)
    add_source(space.contract, "orders", 0)
    space.contract["sources"][1]["selector"]["name"] = "lines"
    space.contract["sources"][1]["relation"]["name"] = "lines"
    integer = space.contract["sources"][0]["fields"][0]
    integer["representation"]["nullable"] = True
    for source, names in zip(space.contract["sources"], (("id", "n"), ("id",))):
        source["fields"] = [
            {**integer, "ordinal": ordinal, "name": name, "column": name}
            for ordinal, name in enumerate(names)
        ]
    parts = ", o JSON" if dialect == "duckdb" else ""
    schema = (
        "CREATE TABLE orders (id BIGINT, n BIGINT);\n"
        f"CREATE TABLE lines (id BIGINT{parts});\n"
    )
    (tmp_path / "schema.sql").write_text(schema, "utf-8")
    sql = f"SELECT id FROM orders AS o WHERE EXISTS ({subquery})"
    found = space.refusal(sql, "--from", "schema.sql")
    assert (found["code"], found["detail"]) == ("PIE-M1003", "sql_column_missing")
    # The way that the refusal names: the table before the column, under a name of its own.
    named = sql.replace("orders AS o ", "orders AS x ").replace("o.n", "n")
    named = re.sub(r"\bWHERE n\b", "WHERE x.n", named)
    space.converts(named, "id", options=("--from", "schema.sql"))
    if dialect == "duckdb":
        duckdb = pytest.importorskip("duckdb", reason="it runs both queries")
        connection = duckdb.connect()
    else:
        connection = sqlite3.connect(":memory:")
    with contextlib.closing(connection) as db:
        for statement in schema.split(";")[:2]:
            db.execute(statement)
        db.execute("INSERT INTO orders VALUES (1, 1), (2, NULL)")
        value = """, '{"n": 1}'""" if parts else ""
        db.execute(f"INSERT INTO lines VALUES (5{value})")
        assert sorted(db.execute(sql).fetchall()) == rows
        if parts:
            for index, columns in enumerate(("orders", "lines")):
                layout = "id AS c0, n AS c1" if columns == "orders" else "id AS c2"
                db.execute(
                    f"CREATE TEMP VIEW pietto_arrow_{index} AS SELECT {layout} FROM {columns}"
                )
        generated = space.bytes("generated.sql").decode()
        meant = db.execute(named).fetchall()
        assert db.execute(generated).fetchall() == meant != rows


def test_a_collation_that_a_file_states_goes_before_the_contracts(
    tmp_path: Path,
) -> None:
    schema = tmp_path / "schema.sql"
    for collation, about in [
        (
            " COLLATE utf8mb4_0900_ai_ci",
            [("text_collation", "p_type utf8mb4_0900_ai_ci")],
        ),
        (" COLLATE utf8mb4_0900_bin", []),
        ("", []),
    ]:
        space = tmp_path / str(len(about)) / (collation.strip() or "none")
        space.mkdir(parents=True)
        (space / "report.sql").write_text(
            "SELECT p_partkey FROM tpch.part WHERE p_type = 'x'", "utf-8"
        )
        (space / "contract.json").write_text(tpch_contract("mysql", ["part"]), "utf-8")
        dump = tpch_schema("mysql", ["part"])
        dump = dump.replace("p_type varchar(200)", f"p_type varchar(200){collation}")
        schema.write_text(dump, "utf-8")
        run = cli.run(
            *("import", "convert", "report.sql", "--dialect", "mysql"),
            *("--database", "tpch", "--emission-contract", "contract.json"),
            *("--name", "report", "--output", "converted", "--from", schema),
            cwd=space,
        )
        assert run.code == 0, run.text
        review = json.loads((space / "converted" / "review.json").read_text("utf-8"))
        named = [
            (p["key"], p["about"])
            for c in review["certificates"]
            for p in c["premises"]
        ]
        assert named == about


def test_a_replaced_sqlite_release_refuses_conversion(tmp_path: Path) -> None:
    space = Space(tmp_path, "sqlite")
    space.contract["target"]["release"] = "3.53.1"
    space.input_error(
        "SELECT id FROM main.events", "emission_contract_read", "for the release"
    )


def test_an_input_error_exits_2_and_writes_nothing(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    run = space.run(REPORT, "--format", "json", database=None)
    assert run.code == 2 and "--database" in run.json["errors"][0]["message"]
    for name in ("", "a\nb", "d" * 64):
        space.input_error(REPORT, "usage", "--database", "--database", name)
    named = REPORT.replace("app.lines", "warehouse.app.lines")
    run = space.run(named, "--format", "json", database="other")
    assert [item["code"] for item in run.json["diagnostics"]] == ["PIE-M1003"]
    contract = space.contract
    for name, part in {"lines": "source of", "where": "", "a b": "ASCII"}.items():
        space.input_error(REPORT, "usage", part, "--name", name)
    space.input_error(REPORT, "usage", "--parameter-types", "--parameter-types", "text")
    (tmp_path / "notes.sql").write_text("SELECT 1 FROM\n", "utf-8")
    for name, kind in {
        "none.sql": "snapshot_format",
        "notes.sql": "draft_input",
    }.items():
        run = space.run(REPORT, "--format", "json", "--from", name)
        assert run.code == 2 and run.json["errors"][0]["kind"].startswith(kind), (
            run.text
        )
        assert not space.output.exists()
    space.contract = example("mysql")
    space.input_error(REPORT, "emission_contract_read", "no emission contract")
    space.contract = {**contract, "sources": []}
    space.input_error(REPORT, "emission_contract_read", "one to 256 sources")
    space.contract = json.loads(json.dumps(contract))
    missing = cli.run(
        *("import", "convert", tmp_path / "none.sql", "--dialect", "sqlite"),
        *("--emission-contract", tmp_path / "contract.json"),
        *("--name", "report", "--output", tmp_path / "converted"),
    )
    assert (missing.code, missing.out) == (2, b"")
    assert missing.err.startswith(b"pietto import convert: error: file_read: ")


@pytest.mark.parametrize(
    ("dialect", "sql"),
    [
        ("postgres", "SELECT order_id FROM app.lines"),
        ("mysql", "SELECT seq FROM app.entries"),
        ("duckdb", "SELECT wait_minutes FROM visits"),
        ("sqlite", "SELECT id FROM main.events"),
    ],
)
def test_a_fault_of_the_contract_names_the_part_and_not_the_sql(
    tmp_path: Path, dialect: str, sql: str
) -> None:
    space = Space(tmp_path, dialect)
    good = json.dumps(space.contract)
    source = space.contract["sources"][0]
    name = source["selector"]["name"]
    # Its last field, which the statement does not read where there is another one.
    field = f"source {name}, field {source['fields'][-1]['name']}"

    def faults(edit: Callable[[Any], object], *messages: str) -> None:
        space.contract = json.loads(good)
        edit(space.contract)
        run = space.run(sql, "--format", "json")
        assert (run.code, run.json["diagnostics"]) == (2, []), run.text
        errors = run.json["errors"]
        assert {error["path"] for error in errors} == {"contract.json"}
        assert len(errors) == len(messages), errors
        for error, message in zip(errors, messages):
            assert message in error["message"], error
        assert not space.output.exists()

    def last(contract: Any) -> Any:
        return contract["sources"][-1]["fields"][-1]["representation"]

    faults(
        lambda c: last(c).update(domain={"kind": "bool01"}),
        f"{field}: PIE-B1002 contract_storage_mismatch. Give this field",
    )
    faults(
        lambda c: last(c)["storage"].update(kind="money"),
        f"not know the storage of a field of the contract, or its precision and scale, or a label of its enum, do not fit: {field}, storage money.",
    )
    faults(
        lambda c: c["sources"][-1]["fields"][-1].update(name="größe"),
        f"keyword of Pietto: source {name}, field größe.",
    )
    faults(
        lambda c: c["sources"][-1].update(premises=[]),
        f"source {name}: PIE-B1001 row_domain_premise_missing. add ",
        f"source {name}: PIE-B1001 read_only_premise_missing. add ",
    )
    faults(
        lambda c: c.update(environment=[]),
        "the contract: PIE-B1004 client_encoding_premise_missing. add ",
    )
    faults(
        lambda c: c["sources"][-1]["premises"][0].update(value="yes"),
        ": sources/0/premises/0/value.",
    )
    # One premise with two values, one that does not fit its fields, and one without a use.
    twice = {"key": "operator_environment", "scope": "statement", "value": "x"}
    faults(
        lambda c: c["environment"].append(twice),
        "the contract: premise operator_environment: PIE-B1005 declared_scope_conflict",
    )
    other = {"key": "value_domain", "scope": "source", "value": {"kind": "bytes"}}
    of = f"source {name}, field "
    # The SQLite rules report the first of them alone.
    fields = source["fields"][:1] if dialect == "sqlite" else source["fields"]
    faults(
        lambda c: c["sources"][-1]["premises"].append(other),
        *(
            f"{of}{field['name']}: PIE-B1005 field_domain_premise_mismatch"
            for field in fields
        ),
    )
    if dialect in ("duckdb", "sqlite"):
        faults(
            lambda c: c["environment"].append({**twice, "key": "identifier_case"}),
            "premise identifier_case: PIE-B1003 premise_not_admitted. remove this premise",
        )
    # Also where the filter of the statement needs what the contract lacks.
    first = source["fields"][0]
    sql += f" WHERE {first['column']} > 1"
    faults(
        lambda c: c["environment"].remove(
            next(p for p in c["environment"] if p["key"] == "operator_environment")
        ),
        "the contract: PIE-B1004 operator_environment_premise_missing. add ",
    )
    faults(
        lambda c: c["sources"][0]["fields"][0]["representation"]["storage"].update(
            kind="money"
        ),
        f"do not fit: source {name}, field {first['name']}, storage money.",
    )


def test_a_fault_of_a_joined_contract_names_its_source(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    add_source(space.contract, "extras", 0)
    # The statement reads the contract's second source first.
    sql = (
        "SELECT a.qty AS k, COUNT(b.qty) AS n FROM app.lines a "
        "LEFT JOIN app.extras b ON a.order_id = b.order_id GROUP BY 1"
    )
    space.refuses(sql, "function call", "PIE-S2333")
    good = json.dumps(space.contract)
    for position, name in enumerate(("extras", "lines")):
        space.contract = json.loads(good)
        source = space.contract["sources"][position]
        domain = source["fields"][2]["representation"]["domain"]
        domain["max"] = "9" * 30
        space.input_error(
            sql.replace("b.qty", "*"),
            "emission_contract_read",
            f"source {name}, field unit_cents: PIE-B1002",
        )
        source["fields"][2] = json.loads(good)["sources"][0]["fields"][2]
        source["premises"].pop()
        space.input_error(
            sql.replace("b.qty", "*"),
            "emission_contract_read",
            f"source {name}: PIE-B1001",
        )


def test_an_empty_directory_is_filled_and_nothing_else_is_replaced(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres")
    space.output.mkdir()
    space.converts(REPORT, "order_id", "n")
    space.program()
    space.output.mkdir()
    (space.output / "notes.txt").write_text("mine", "utf-8")

    def refused(message: str, *output: str) -> None:
        run = space.run(REPORT, "--format", "json", *output)
        assert run.code == 2
        [error] = run.json["errors"]
        assert error["kind"] == "output_path" and message in error["message"], error

    refused("is not empty")
    assert os.listdir(space.output) == ["notes.txt"]
    (space.output / "notes.txt").unlink()
    space.output.rmdir()
    space.output.write_text("a file", "utf-8")
    refused("is no directory")
    assert space.output.read_text("utf-8") == "a file"
    refused("parent directory", "--output", "absent/converted")
    # A shell that stands in the output would go on in a directory that is gone.
    here = tmp_path / "here"
    here.mkdir()
    files = [tmp_path / "report.sql", tmp_path / "contract.json"]
    for output in (".", here):
        run = cli.run(
            *(
                "import",
                "convert",
                files[0],
                "--dialect",
                "postgres",
                "--name",
                "report",
            ),
            *("--emission-contract", files[1], "--database", "warehouse"),
            *("--output", output),
            cwd=here,
        )
        assert run.code == 2 and b"working directory" in run.err
        assert here.is_dir()


@pytest.mark.skipif(sys.platform != "linux", reason="Linux writes by descriptor")
def test_a_directory_that_cannot_be_written_stays(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    (tmp_path / "real").mkdir()
    (tmp_path / "link").symlink_to("real")
    mine = tmp_path / "real" / "mine"
    mine.mkdir()
    mine.chmod(0o755)
    # The writer opens no parent through a link.
    run = space.run(REPORT, "--format", "json", "--output", "link/mine")
    assert (run.code, run.json["errors"][0]["kind"]) == (2, "output_write")
    assert mine.stat().st_mode & 0o777 == 0o755 and not os.listdir(mine)
    assert space.run(REPORT, "--output", "real/mine").code == 0
    assert mine.stat().st_mode & 0o777 == 0o700
    # A file system without anonymous files.
    if os.access("/dev/mqueue", os.W_OK):
        run = space.run(REPORT, "--format", "json", "--output", "/dev/mqueue/pietto")
        [error] = run.json["errors"]
        assert (run.code, error["kind"]) == (2, "batch_output_platform")
        assert "stdout" not in error["message"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_drafted_contract_converts_beside_every_text_column(
    tmp_path: Path, dialect: str
) -> None:
    schema = {
        "postgres": (
            "CREATE TABLE app.customers (\n    id bigint NOT NULL,\n    qty integer,\n"
            "    maker character varying(80),\n    title character varying,\n"
            "    code character(3)\n);\n"
        ),
        "mysql": (
            "CREATE DATABASE app;\nUSE app;\nCREATE TABLE `customers` (\n"
            "  `id` bigint NOT NULL,\n  `qty` int DEFAULT NULL,\n  `maker` text,\n"
            "  `title` longtext,\n  `code` char(3) DEFAULT NULL,\n  PRIMARY KEY (`id`)\n"
            ") ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;\n"
        ),
    }[dialect]
    (tmp_path / "schema.sql").write_text(schema, "utf-8")
    root = tmp_path / "drafted"
    root.mkdir()
    config = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
    (root / "pietto.toml").write_text(config, "utf-8")
    draft = cli.run(
        *("contract", "draft", "--project", root, "--dialect", dialect),
        *("--from", tmp_path / "schema.sql", "--module", "main.pietto"),
        *("--emission-contract", "contract.json", "--write"),
    )
    assert draft.code == 0, draft.text
    space = Space(tmp_path, dialect, json.loads((root / "contract.json").read_bytes()))
    table = "app.customers"
    space.converts(f"SELECT id, qty FROM {table} WHERE qty >= 2", "id", "qty")
    program = space.program()
    for name in ("maker", "title", "code"):
        assert f"    {name}: Text | None\n" in program
    space.converts(
        f"SELECT maker, title FROM {table} WHERE code IS NOT NULL", "maker", "title"
    )
    space.program()
    space.converts(
        f"SELECT qty, COUNT(code) AS n FROM {table} GROUP BY qty", "qty", "n"
    )
    space.program()
    sql = f"SELECT id, code FROM {table}"
    if dialect == "mysql":
        space.converts(sql, "id", "code")
        return
    # PostgreSQL shows the spaces of a char(n), which a Text of Pietto does not have.
    found = space.refusal(sql)
    assert (found["code"], found["detail"]) == NOT_ADMITTED
    assert found["column"] == sql.index("code") + 1 and "char(n)" in found["message"]
    ordered = f"SELECT id, maker FROM {table} ORDER BY id, maker"
    space.converts(ordered, "id", "maker")
    space.program()
    # Code points are not the order of a language.
    fields = space.contract["sources"][0]["fields"]
    fields[2]["representation"]["domain"]["collation"] = "en_US.utf8"
    for sql in (
        ordered,
        f"WITH r AS (SELECT id, maker AS label FROM {table}) SELECT id, label FROM r "
        "ORDER BY id, label",
    ):
        found = space.refusal(sql)
        assert (
            found["construct"] == "ORDER BY item" and "code points" in found["message"]
        )
        assert found["column"] == sql.rindex(" ") + 2
    space.converts(ordered.removesuffix(", maker"), "id", "maker")


@pytest.mark.parametrize("source", ["postgres", "tsql"])
def test_a_table_can_have_more_columns_than_a_contract_sources(
    tmp_path: Path, source: str
) -> None:
    target = ("--target", "postgres") if source == "tsql" else ()
    space = Space(tmp_path, "postgres", source=source)
    fields = space.contract["sources"][0]["fields"]
    for n in range(len(fields), 300):
        fields.append({**fields[0], "ordinal": n, "name": f"c{n}", "column": f"c{n}"})
    sql = "SELECT order_id, c299 FROM app.lines"
    space.converts(sql, "order_id", "c299", options=target)
    assert "    c299: Int\n" in space.program()
    # Past any count a field still needs its place.
    fields[299]["ordinal"] = 300
    space.input_error(sql, "emission_contract_read", "field c299.", *target)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_drafted_contract_converts_beside_an_enum_column(
    tmp_path: Path, dialect: str
) -> None:
    kind, start = {
        "postgres": (
            "app.mood",
            "CREATE SCHEMA app;\nCREATE TYPE app.mood AS ENUM ('sad', 'no', 'ok');\n",
        ),
        "mysql": ("enum('sad','no','ok')", "CREATE DATABASE app;\nUSE app;\n"),
    }[dialect]
    schema = (
        f"{start}CREATE TABLE orders (id bigint NOT NULL, total bigint NOT NULL);\n"
        f"CREATE TABLE person (id bigint NOT NULL, mood {kind} NOT NULL, was {kind});\n"
    )
    if dialect == "postgres":
        schema = schema.replace("TABLE ", "TABLE app.")
    else:
        schema = schema.replace(");\nCREATE", ") CHARSET=utf8mb4;\nCREATE")
        schema = schema.removesuffix(";\n") + " CHARSET=utf8mb4;\n"
    (tmp_path / "schema.sql").write_text(schema, "utf-8")
    root = tmp_path / "drafted"
    root.mkdir()
    config = 'schema_version = 2\n\n[sources]\ninclude = ["*.pietto"]\n'
    (root / "pietto.toml").write_text(config, "utf-8")
    draft = cli.run(
        *("contract", "draft", "--project", root, "--dialect", dialect),
        *("--from", tmp_path / "schema.sql", "--module", "main.pietto"),
        *("--emission-contract", "contract.json", "--write"),
    )
    assert draft.code == 0, draft.text
    space = Space(tmp_path, dialect, json.loads((root / "contract.json").read_bytes()))
    # A statement that reads no enum, and not its table either.
    sql = "SELECT id, total FROM app.orders WHERE total > 5"
    space.converts(sql, "id", "total")
    assert "enum ImportedEnum1: sad, no, ok\n" in space.program()
    sql = "SELECT mood, count(*) AS n FROM app.person GROUP BY mood ORDER BY mood"
    space.converts(sql, "mood", "n")
    space.program()
    # A generated type must leave even an unread source its own name.
    sources = {s["relation"]["name"]: s["selector"] for s in space.contract["sources"]}
    sources["person"]["name"] = "ImportedEnum1"
    sources["orders"]["name"] = "ImportedEnum2"
    sql = "SELECT id, mood FROM app.person ORDER BY mood, id"
    space.converts(sql, "id", "mood")
    module = space.program()
    assert "enum ImportedEnum3: sad, no, ok\n" in module
    assert "mood: ImportedEnum3\n    was: ImportedEnum3 | None\n" in module
    sources["orders"]["name"] = "report"
    space.input_error(sql, "usage", "--name is the name of a source")
    sources["orders"]["name"] = "orders"
    sources["person"]["name"] = "person"
    # MySQL sorts the text that it makes of the two by its letters.
    sql = "SELECT id FROM app.person ORDER BY coalesce(was, mood), id"
    if dialect == "postgres":
        space.converts(sql, "id")
        return
    for statement in (
        sql,
        "SELECT id, row_number() OVER (ORDER BY coalesce(was, mood), id) AS r FROM app.person",
        "SELECT id, mood AS x FROM app.person UNION ALL SELECT id, was FROM app.person ORDER BY x, id",
    ):
        found = space.refusal(statement)
        assert (found["code"], found["detail"]) == NOT_ADMITTED
        assert "sort by letters" in found["message"]


def test_a_sqlite_amount_is_read_where_the_file_stores_its_value(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "sqlite")
    fields = space.contract["sources"][0]["fields"]
    fields.append({"ordinal": len(fields), "name": "price", "column": "price"})
    for kind in ("text", "integer", "real"):
        fields[-1]["representation"] = {
            "storage": {"kind": f"sqlite_decimal_{kind}"},
            "domain": {"kind": "decimal", "precision": 12, "scale": 2, "min": "0"},
            "nullable": True,
        }
        space.converts("SELECT id FROM main.events WHERE price IS NOT NULL", "id")
        assert "price: Decimal(12, 2) | None" in space.program()
        for sql, admitted in [
            ("SELECT id, price FROM main.events", kind != "integer"),
            ("SELECT id, id AS n FROM main.events WHERE price > 9.5", kind == "real"),
        ]:
            if admitted:
                space.converts(sql, "id", "price" if "id, price" in sql else "n")
                space.program()
                continue
            found = space.refusal(sql)
            assert found["code"] == "PIE-M1004" and found["construct"] == "column"
            assert found["detail"] == "sql_type_unrepresentable"
            assert found["column"] == sql.index("price") + 1


def test_brackets_up_to_the_limit_convert_whatever_stands_between_them(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres")
    for opened in ("(", "(qty = 1 OR ", "(qty = 1 AND order_id = 2 OR qty = 3 AND "):
        for count in (32, 33):
            sql = (
                f"SELECT qty FROM app.lines WHERE {opened * count}qty = 2{')' * count}"
            )
            if count == 32:
                space.converts(sql, "qty")
                space.program()
            else:
                space.refuses(sql, "more than 32 open brackets")
    space.refuses(f"SELECT {'- ' * 200}1 AS x FROM app.lines", "nesting too deep")


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb", "sqlite"])
def test_an_operator_that_touches_a_sign_reads_as_the_engine_reads_it(
    tmp_path: Path, dialect: str
) -> None:
    space = Space(tmp_path, dialect)
    select, column = {
        "postgres": ("SELECT /* a!=-1 */\nqty FROM app.lines WHERE", "qty"),
        "mysql": ("SELECT seq FROM app.entries WHERE", "seq"),
        "duckdb": ("SELECT wait_minutes FROM visits WHERE", "wait_minutes"),
        "sqlite": ("SELECT id FROM main.events WHERE", "id"),
    }[dialect]
    # The parser itself takes no `<>-` on postgres, which the server reads.
    other = () if dialect == "postgres" else ("<>-3", ">=-3")
    for text in ("!= -3", "!=-3", "!=+3", *other):
        sql = f"{select} {column} {text}"
        if text[:2] == "!=" and " " not in text and dialect in ("postgres", "duckdb"):
            found = space.refusal(sql)
            assert (found["code"], found["construct"]) == ("PIE-M1001", "operator")
            line = sql.split("\n")[-1]
            assert found["column"] == line.index("!=") + 1
        else:
            space.converts(sql, column)
            space.program()


@pytest.mark.parametrize(
    ("clause", "construct"),
    [
        ("GROUP BY ALL", "GROUP BY ALL"),
        ("GROUP BY ()", "GROUP BY ()"),
        ("FOR UPDATE", "FOR UPDATE"),
        ("FOR SHARE", "FOR SHARE"),
        ("FETCH FIRST ROW ONLY", "FETCH"),
    ],
)
def test_a_clause_without_a_node_has_its_place(
    tmp_path: Path, clause: str, construct: str
) -> None:
    space = Space(tmp_path, "postgres")
    found = space.refusal(
        f"SELECT qty /* {clause} */, order_id\nFROM app.lines {clause.lower()}"
    )
    assert found["construct"] == construct
    assert (found["line"], found["column"]) == (2, 16)
    assert (found["end_line"], found["end_column"]) == (2, 16 + len(construct))
    for sql, name in {
        "SELECT qty INTO copied\nFROM app.lines": "INTO",
        "SELECT ALL qty\nFROM app.lines": "SELECT ALL",
    }.items():
        assert space.refusal(sql)["construct"] == name


@pytest.mark.parametrize(
    ("dialect", "open_numeric"),
    [
        ("postgres", False),
        ("postgres", True),
        ("mysql", False),
        ("duckdb", False),
    ],
)
def test_decimal_columns_keep_width_scale_and_nullability(
    tmp_path: Path, dialect: str, open_numeric: bool
) -> None:
    table, (p, s) = {
        "postgres": ("app.lines", (65, 65)),
        "mysql": ("app.entries", (65, 30)),
        "duckdb": ("visits", (38, 38)),
    }[dialect]
    space = Space(tmp_path, dialect)
    add_decimal(space.contract, "price", 12, 2)
    add_decimal(space.contract, "gross_fee", p, s, nullable=False)
    add_decimal(space.contract, "unused_fee", 1, 0, nullable=False)
    valid = json.dumps(space.contract)
    sql = f"SELECT price AS amount, gross_fee FROM {table} WHERE price IS NULL"
    last = ("sources", 0, "fields", -1, "representation")

    def broken(key: str, value: object) -> None:
        space.contract = json.loads(valid)
        node = space.contract
        for step in last:
            node = node[step]
        node[key] = value
        # A malformed representation fails also where the SQL does not read the field.
        space.input_error(sql, "emission_contract_read", "storage")

    kind = json.loads(valid)["sources"][0]["fields"][-1]["representation"]["storage"]
    for precision, scale in [(0, 0), (1, 2), (p + 1, 0), (p, s + 1)]:
        broken("storage", {**kind, "precision": precision, "scale": scale})
    broken("storage", {**kind, "scale": None})
    broken("storage", {**kind, "scale": "0"})
    broken("domain", {"kind": "decimal", "precision": 1, "scale": 1})
    space.contract = json.loads(valid)
    if open_numeric:  # A `numeric` without digits has those of the field.
        [price] = [
            field["representation"]["storage"]
            for field in space.contract["sources"][0]["fields"]
            if field["name"] == "price"
        ]
        price |= {"precision": None, "scale": None}
    review = space.converts(sql, "amount", "gross_fee")
    assert [
        (column["type"]["parameters"], column["nullable"])
        for column in review["columns"]
    ] == [
        ({"precision": 12, "scale": 2}, True),
        ({"precision": p, "scale": s}, False),
    ]
    program = space.program()
    assert "unused_fee: Decimal(1, 0)\n" in program
    assert "where price is None" in program


@pytest.mark.parametrize(
    ("dialect", "table", "column", "value", "written"),
    [
        (
            "postgres",
            "app.lines",
            "order_id",
            "{}",
            "CAST(-9223372036854775808 AS pg_catalog.int8)",
        ),
        (
            "postgres",
            "app.lines",
            "qty",
            "CAST({} AS bigint)",
            "CAST(-9223372036854775808 AS pg_catalog.int8)",
        ),
        (
            "mysql",
            "app.entries",
            "seq",
            "{}",
            "CAST(-9223372036854775808 AS SIGNED)",
        ),
        (
            "duckdb",
            "visits",
            "wait_minutes",
            "{}",
            "CAST(-9223372036854775808 AS BIGINT)",
        ),
        ("sqlite", "main.events", "id", "{}", "(-9223372036854775808)"),
    ],
)
def test_a_filter_keeps_the_smallest_integer_and_refuses_the_next(
    tmp_path: Path, dialect: str, table: str, column: str, value: str, written: str
) -> None:
    space = Space(tmp_path, dialect)
    sql = f"SELECT {column} FROM {table} WHERE {column} >= {value}"
    for outside in ("-9223372036854775809", "9223372036854775808"):
        space.refuses(sql.format(outside), "literal", "PIE-M1004")
    space.converts(sql.format("-9223372036854775808"), column)
    assert f">= {written}" in space.bytes("generated.sql").decode()


def test_postgres_blocks_keep_their_scope(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    for sql, construct in [
        ("WITH RECURSIVE r AS (SELECT qty FROM app.lines) SELECT qty FROM r", "WITH"),
        (
            "WITH r AS MATERIALIZED (SELECT qty FROM app.lines) SELECT qty FROM r",
            "CTE",
        ),
        (
            "WITH r AS (SELECT qty FROM app.lines) SELECT qty FROM app.lines",
            "CTE that no block reads",
        ),
        (
            'WITH "two words" AS (SELECT qty FROM app.lines) SELECT qty FROM "two words"',
            "CTE",
        ),
    ]:
        space.refuses(sql, construct)
    # A word that begins a declaration in Pietto names no `let`.
    space.converts(
        "WITH source AS (SELECT order_id, qty FROM app.lines) SELECT * FROM source",
        "order_id",
        "qty",
    )
    assert "    from source_rows\n    select:\n        order_id\n        qty\n" in (
        space.program()
    )
    space.converts(
        "WITH raw_lines AS (SELECT qty FROM app.lines), qty_rows AS "
        "(SELECT qty AS amount FROM raw_lines WHERE qty > 0) SELECT amount FROM qty_rows",
        "amount",
    )
    program = space.program()
    assert "    let raw_lines:" in program and "    let qty_rows:" in program
    # A CTE hides the table of its name; the module gives it a name of its own.
    space.converts(
        "WITH lines AS (SELECT qty AS q FROM app.lines) SELECT q FROM lines", "q"
    )
    assert "    from lines_2\n" in space.program()
    review = space.converts(
        "WITH r(item,amount) AS (SELECT order_id,qty FROM app.lines "
        "WHERE qty >= CAST(0 AS pg_catalog.int8)) SELECT item, COUNT(1) AS n, "
        "CAST(SUM(CAST(amount AS pg_catalog.int8)) AS pg_catalog.int8) AS total "
        "FROM r GROUP BY 1 ORDER BY 2 DESC NULLS LAST",
        "item",
        "n",
        "total",
    )
    assert review["outline"]["blocks"][0]["cte_columns"] == ["item", "amount"]
    program = space.program()
    for line in [
        "item = order_id",
        "amount = qty",
        "group by item",
        "n = count()",
        "total = sum(amount)",
        "order by n desc",
    ]:
        assert line in program


def test_no_keyword_of_pietto_reaches_the_converted_module(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    grammar = (EXAMPLES.parents[1] / "grammar" / "Pietto.g4").read_text("utf-8")
    words = sorted(set(re.findall("'([A-Za-z]+)'", grammar)))
    assert {"select", "where", "let", "None"} < set(words)
    codes = set()
    for word in words:
        named = space.run(REPORT, "--format", "json", "--name", word)
        if named.code:
            assert named.json["errors"][0]["kind"] == "usage", named.text
        else:
            space.program()
        for sql in (
            f'SELECT "{word}".qty FROM app.lines "{word}" JOIN app.lines b '
            f'ON "{word}".qty = b.qty',
            f'WITH "{word}" AS (SELECT qty FROM app.lines) SELECT qty FROM "{word}"',
            f'SELECT qty AS "{word}" FROM app.lines',
        ):
            run = space.run(sql, "--format", "json")
            if run.code:
                codes.add(run.json["diagnostics"][0]["code"])
            else:
                space.program()
    assert codes == {"PIE-M1002"}


def test_postgres_joins_keep_their_order_and_nullability(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    add_source(space.contract, "extras", 0)
    review = space.converts(
        "SELECT a.order_id AS oid, b.qty AS amount FROM app.lines AS a "
        "LEFT JOIN app.extras AS b ON a.order_id=b.order_id WHERE a.qty > 0",
        "oid",
        "amount",
    )
    tables = review["source"]["tables"]
    assert [item["project_source"] for item in tables] == ["extras", "lines"]
    assert review["columns"][1]["nullable"] is True


@pytest.mark.parametrize(
    ("target", "field", "table", "nullable"),
    [
        ("postgres", "qty", "app.lines", False),
        ("mysql", "seq", "app.entries", False),
        ("duckdb", "wait_minutes", "visits", True),
        ("sqlite", "id", "main.events", False),
    ],
)
def test_a_window_sum_at_offset_zero_still_reads_the_current_row(
    tmp_path: Path, target: str, field: str, table: str, nullable: bool
) -> None:
    space = Space(tmp_path, target)
    for bounds, contains_row in (
        ("0 following and unbounded following", True),
        ("3 preceding and 0 preceding", True),
        ("0 following and 0 following", True),
        ("1 following and 2 following", False),
        ("3 preceding and 1 preceding", False),
    ):
        window = f"order by {field} rows between {bounds}"
        review = space.converts(
            f"SELECT SUM({field}) OVER ({window}) AS s FROM {table}", "s"
        )
        kept = nullable or not contains_row
        assert review["columns"][0]["nullable"] is kept
        value = f"sum({field}) window({window})"
        if kept:
            value += f" if count({field}) window({window}) > 0 else None"
        assert space.program().endswith(f"        s = {value}\n")


def test_postgres_guarded_sums_check_both_operands_and_the_order(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "postgres")
    space.contract["sources"][0]["fields"][1]["representation"] = {
        "storage": {"kind": "pg_int4"},
        "nullable": True,
        "domain": {"kind": "int_range", "min": "-2147483648", "max": "2147483647"},
    }
    sql = (
        "SELECT order_id, CASE WHEN MAX(qty) IS NULL THEN NULL "
        "ELSE COALESCE(SUM(qty), 0) END AS total FROM app.lines GROUP BY 1"
    )
    for old, new, construct in [
        ("MAX(qty) IS", "MAX(qty) FILTER (WHERE qty > 0) IS", "FILTER"),
        ("MAX(qty)", "MAX(qty ORDER BY order_id)", "function call"),
        ("MAX(qty)", "{fn MAX(qty)}", "function call"),
        ("SUM(qty)", "SUM(qty ORDER BY order_id DESC)", "function call"),
        ("SUM(qty), 0)", "SUM(qty), 0 ORDER BY order_id)", "function call"),
        ("COALESCE(SUM(qty), 0)", "{fn COALESCE(SUM(qty), 0)}", "function call"),
        ("SUM(qty)", "SUM(DISTINCT qty)", "function call"),
        ("BY 1", "BY 1 ORDER BY 3 DESC NULLS LAST", "ORDER BY item"),
    ]:
        space.refuses(sql.replace(old, new), construct)
    # Any other CASE over aggregates stays one.
    for old, new, line in [
        ("MAX(qty)", "MAX(order_id)", "None if max(order_id) is None else sum(qty)"),
        ("THEN NULL", "THEN 0", "0 if max(qty) is None else sum(qty)"),
        (
            ", 0)",
            ", 1)",
            "None if max(qty) is None else "
            "coalesce(sum(qty) if count(qty) > 0 else None, 1)",
        ),
    ]:
        space.converts(sql.replace(old, new), "order_id", "total")
        assert f"total = {line}\n" in space.program()
    ordered = (
        sql.replace("total FROM", "total, SUM(qty) AS also_total FROM")
        + " ORDER BY 2 DESC NULLS LAST, also_total ASC NULLS FIRST, 1"
    )
    space.refuses(ordered.replace("AS also_total", "AS TOTAL"), "output label")
    review = space.converts(ordered, "order_id", "total", "also_total")
    assert review["columns"][1]["nullable"] is True
    program = space.program()
    assert "total = sum(qty)" in program
    assert "order by total desc, also_total nulls first, order_id\n" in program, program


def test_postgres_parameters_are_declared_in_their_order(tmp_path: Path) -> None:
    space = Space(tmp_path, "postgres")
    sql = "SELECT order_id FROM app.lines WHERE qty > $1 AND order_id < $2"
    space.refuses(sql, "parameter")
    types = ("--parameter-types", "int8,int8")
    found = space.refusal(sql.replace("$2", "$3"), *types)
    assert (found["construct"], found["column"]) == ("parameter", sql.index("$2") + 1)
    # A query that reads $2 first would take the two values in the other order.
    swapped = sql.replace("$1", "$3").replace("$2", "$1").replace("$3", "$2")
    space.input_error(swapped, "usage", "$1, $2", *types)
    space.input_error(sql, "usage", "$1, $2", "--parameter-types", "int8,int8,int8")
    # The compiler takes no more than 64.
    tests = [f"qty = ${number}" for number in range(1, 66)]
    for count in (64, 65):
        many = "SELECT order_id FROM app.lines WHERE " + " OR ".join(tests[:count])
        given = ("--parameter-types", ",".join(["int8"] * count))
        if count == 64:
            space.converts(many, "order_id", options=given)
            space.program()
        else:
            space.input_error(many, "usage", "at most 64", *given)
    space.contract["sources"][0]["fields"][2]["name"] = "arg1"
    space.input_error(sql, "usage", "arg1 for $1", *types)
    space.contract = example("postgres")
    review = space.converts(sql, "order_id", options=types)
    declared = review["source"]["parameter_types"]
    assert [(item["name"], item["server_index"]) for item in declared] == [
        ("arg1", 1),
        ("arg2", 2),
    ]
    assert "query report(arg1: Int | None, arg2: Int | None):" in space.program()


def test_mysql_counts_keep_the_grain_of_the_input(tmp_path: Path) -> None:
    space = Space(tmp_path, "mysql")
    add_decimal(space.contract, "price", 12, 2)
    space.converts(
        "SELECT delta_cents, COUNT(price) AS n, COUNT(1) AS qty "
        "FROM app.entries GROUP BY delta_cents",
        *("delta_cents", "n", "qty"),
    )
    program = space.program()
    assert "n = count(price)" in program and "qty = count()" in program
    add_source(space.contract, "items", 1)
    for kind in ("left", "inner"):
        sql = (
            f"SELECT a.seq AS k, COUNT(*) AS n FROM app.entries AS a {kind} JOIN "
            "app.`items` AS b ON a.seq = b.seq GROUP BY a.seq"
        )
        for old, new, construct, code in [
            ("COUNT(*)", "COUNT(b.price)", "function call", "PIE-S2333"),
            ("COUNT(*)", "COUNT (*)", "space before the parenthesis", "PIE-M1002"),
            ("COUNT(*)", "SUM(b.price)", "function call", "PIE-S2333"),
            (
                "BY a.seq",
                "BY b.seq",
                "column that is not grouped",
                "PIE-M1002",
            ),
        ]:
            space.refuses(sql.replace(old, new), construct, code)
        tables = space.converts(sql, "k", "n")["source"]["tables"]
        assert [item["project_source"] for item in tables] == ["entries", "items"]
        assert f"{kind} join b on a.seq == b.seq" in space.program()


def test_a_mysql_total_needs_no_declared_key(tmp_path: Path) -> None:
    space = Space(tmp_path, "mysql")
    sql = "SELECT SUM(price) AS total FROM app.entries"
    entries = json.dumps(space.contract)
    for precision in (12, 43, 44):
        space.contract = json.loads(entries)
        add_decimal(space.contract, "price", precision, 2)
        review = space.converts(sql, "total")
        assert review["columns"][0]["nullable"] is True
        assert review["columns"][0]["type"]["parameters"] == {
            "precision": max(precision, min(precision + 19, 38)),
            "scale": 2,
        }
        assert "unique(" not in space.program()


def test_a_mysql_query_that_pietto_wrote_reads_as_without_its_hint(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "mysql")

    def generated(sql: str) -> str:
        space.converts(sql, "d")
        text = space.bytes("generated.sql").decode()
        space.program()
        return text

    hint = "/*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ "
    own = generated("SELECT delta_cents AS d FROM app.entries")
    assert generated(f"SELECT {hint}delta_cents AS d FROM app.entries") == own
    assert own.count(hint) == 1
    assert generated(own) == generated(own.replace(hint, ""))
    other = hint.replace("firstmatch=on", "firstmatch=off")
    space.refuses(f"SELECT {other}delta_cents FROM app.entries", "optimizer hint")
    found = space.refusal(f"SELECT {hint}\ndelta_cents /* a /* b */ FROM app.entries")
    assert (found["construct"], found["line"], found["column"]) == ("comment", 2, 13)
    space.converts(
        "SELECT delta_cents /* a note */ FROM app.entries -- b", "delta_cents"
    )


@pytest.mark.parametrize(
    ("dialect", "table", "column", "nulls"),
    [
        ("postgres", "app.lines", "qty", "first"),
        ("duckdb", "visits", "wait_minutes", "last"),
    ],
)
def test_the_outline_places_null_where_the_dialect_does(
    tmp_path: Path, dialect: str, table: str, column: str, nulls: str
) -> None:
    sql = f"SELECT {column} FROM {table} ORDER BY {column} DESC"
    review = Space(tmp_path, dialect).converts(sql, column)
    [key] = review["outline"]["blocks"][0]["order_by"]
    assert (key["nulls"], key["nulls_explicit"]) == (nulls, False)


@pytest.mark.parametrize(
    ("dialect", "table", "column"),
    [
        ("postgres", "app.lines", "qty"),
        ("mysql", "app.entries", "seq"),
        ("duckdb", "visits", "wait_minutes"),
        ("sqlite", "events", "id"),
    ],
)
def test_the_outline_tells_a_cte_from_a_table(
    tmp_path: Path, dialect: str, table: str, column: str
) -> None:
    space = Space(tmp_path, dialect)
    block = f"SELECT {column} FROM {table}"
    # Only MySQL tells the letters of the two names apart.
    name = "picked" if dialect == "mysql" else "Picked"
    sql = (
        f"WITH {name} AS ({block}) SELECT p.{column} FROM picked AS p "
        f"JOIN {table} AS t ON t.{column} = p.{column}"
    )
    source = ("source", table, None)
    for text, inputs in (
        (sql, [[source], [("cte", "picked", "picked"), source]]),
        (f"WITH a AS (WITH b AS ({block}) SELECT * FROM b) SELECT * FROM a", None),
    ):
        outline = space.converts(text, column)["outline"]
        found = outline and [
            [(read["kind"], read["name"], read["cte"]) for read in part["inputs"]]
            for part in outline["blocks"]
        ]
        assert found == inputs, text
        space.program()


def test_duckdb_counts_keep_nullable_keys_and_an_explicit_order(tmp_path: Path) -> None:
    space = Space(tmp_path, "duckdb")
    space.converts(
        "SELECT wait_minutes AS minutes, COUNT(wait_minutes) AS known, COUNT(*) AS n "
        "FROM visits WHERE wait_minutes IS NULL OR wait_minutes >= 3 GROUP BY wait_minutes",
        *("minutes", "known", "n"),
    )
    program = space.program()
    assert "where (wait_minutes is None or wait_minutes >= 3)" in program
    assert "known = count(wait_minutes)" in program and "n = count()" in program
    add_source(space.contract, "partners", 0, column="region")
    representation = space.contract["sources"][0]["fields"][0]["representation"]
    representation["nullable"] = False
    sql = (
        "SELECT b.region AS k, COUNT(1) AS n FROM visits a LEFT JOIN partners b "
        "ON a.wait_minutes=b.region GROUP BY 1 ORDER BY 2 DESC NULLS LAST\n"
        "-- Generated by example\n"
    )
    for old, new, construct, code in [
        ("COUNT(1)", "SUM(a.wait_minutes)", "function call", "PIE-S2333"),
        ("GROUP BY 1", "GROUP BY 2", "function call", "PIE-M1002"),
        ("BY 2 DESC", "BY 3 DESC", "ORDER BY item", "PIE-M1002"),
        ("LEFT JOIN", "SEMI JOIN", "JOIN", "PIE-M1002"),
        ("COUNT(1)", "COUNT(b.region)", "function call", "PIE-S2333"),
        # DuckDB ends the comment there, the parser does not.
        ("example", "example\rWHERE a.wait_minutes = 7", "comment", "PIE-M1002"),
        ("example", "example\nWHERE a.wait_minutes = 7", "SQL text", "PIE-M1001"),
        ("example", "{{ input }}", "template", "PIE-M1002"),
    ]:
        space.refuses(sql.replace(old, new), construct, code)
    folded = sql.replace("partners b", "partners A").replace("b.region", "A.region")
    space.refuses(folded, "table")
    space.converts(
        sql.replace("LEFT JOIN", "INNER JOIN").replace("COUNT(1)", "COUNT(b.region)"),
        *("k", "n"),
    )
    assert "n = count()" in space.program()
    review = space.converts(sql, "k", "n")
    assert [column["nullable"] for column in review["columns"]] == [True, False]
    block = review["outline"]["blocks"][0]
    assert (block["group_by"], block["order_by"][0]["nulls"]) == (["1"], "last")
    program = space.program()
    for line in [
        "left join b on a.wait_minutes == b.wait_minutes",
        "group by b.wait_minutes",
        "n = count()",
        "order by n desc",
    ]:
        assert line in program


def test_duckdb_sums_need_the_checked_cast_or_a_decimal_column(tmp_path: Path) -> None:
    space = Space(tmp_path, "duckdb")
    add_decimal(space.contract, "fee", 19, 0)
    alone = json.dumps(space.contract)
    checked = "CAST(SUM(wait_minutes) AS BIGINT)"

    def guard(tested: str, added: str, empty: str, fallback: str) -> str:
        return (
            f"CASE WHEN MAX({tested}) IS NULL THEN {empty} "
            f"ELSE COALESCE(SUM({added}), {fallback}) END"
        )

    sql = (
        f"SELECT wait_minutes AS k, COUNT(*) AS n, {checked} AS total, SUM(fee) AS fees "
        "FROM visits GROUP BY 1 ORDER BY 2 DESC NULLS LAST"
    )
    # A cast that gives another value or another type where the sum passes 64 bits.
    for old, new in [
        (checked, "TRY_CAST(SUM(wait_minutes) AS BIGINT)"),
        (checked, "CAST(SUM(wait_minutes) AS INTEGER)"),
        (checked, "CAST(SUM(wait_minutes) AS HUGEINT)"),
        (checked, "CAST(SUM(DISTINCT wait_minutes) AS BIGINT)"),
        (checked, "CAST(SUM(fee) AS BIGINT)"),
        ("SUM(fee)", "SUM(DISTINCT fee)"),
    ]:
        found = space.refusal(sql.replace(old, new))
        assert (found["code"], found["detail"]) == NOT_ADMITTED, (new, found)
    # The guard tests and adds one column, with the exact NULL and zero results.
    known = "coalesce(sum(fee) if count(fee) > 0 else None, 1)"
    for other, total in [
        (guard("wait_minutes", "fee", "NULL", "0"), "sum(fee)"),
        (guard("fee", "fee", "NULL", "1"), known),
        (guard("fee", "fee", "0", "0"), "sum(fee)"),
    ]:
        space.converts(sql.replace("SUM(fee)", other), "k", "n", "total", "fees")
        assert f"is None else {total}\n" in space.program()
    # Without the cast DuckDB's sum goes on past 64 bits, where the module's fails.
    review = space.converts(sql, "k", "n", "total", "fees")
    space.program()
    ranges = [p for c in review["certificates"] for p in c["premises"]]
    assert [p["about"] for p in ranges] == ["at most 38 digits"]
    review = space.converts(
        sql.replace(checked, "SUM(wait_minutes)"), *"k n total fees".split()
    )
    ranges = [p for c in review["certificates"] for p in c["premises"]]
    assert [p["about"] for p in ranges] == ["signed 64 bits", "at most 38 digits"]
    space.program()
    # The contract declares no unique key, so the JOIN could repeat the summed rows.
    add_source(space.contract, "partners", 1)
    space.refuses(
        "SELECT a.wait_minutes AS k, SUM(a.fee) AS fees FROM visits a INNER JOIN "
        "partners b ON a.wait_minutes=b.wait_minutes GROUP BY 1",
        "function call",
        "PIE-S2333",
    )
    space.converts(
        "SELECT a.wait_minutes AS k, a.fee AS fee FROM visits a INNER JOIN partners b "
        "ON a.wait_minutes=b.wait_minutes",
        *("k", "fee"),
    )
    space.program()
    space.contract = json.loads(alone)
    review = space.converts(sql, "k", "n", "total", "fees")
    assert [column["type"]["name"] for column in review["columns"][2:]] == [
        "Int",
        "Decimal",
    ]
    assert review["columns"][3]["type"]["parameters"] == {"precision": 38, "scale": 0}
    assert [column["nullable"] for column in review["columns"][2:]] == [True, True]
    generated = space.bytes("generated.sql").decode()
    assert 'coalesce(CAST(sum("c0") AS BIGINT), 0) AS "' in generated
    assert 'coalesce(sum("c1"), CAST(0 AS DECIMAL(38,0))) AS "' in generated
    program = space.program()
    for name, read in (("total", "wait_minutes"), ("fees", "fee")):
        assert f"{name} = sum({read}) if count({read}) > 0 else None\n" in program
    space.converts(
        f"SELECT wait_minutes, {guard('fee', 'fee', 'NULL', '0')} AS fees FROM visits "
        "GROUP BY wait_minutes\n-- Generated by example\n",
        *("wait_minutes", "fees"),
    )
    assert "fees = sum(fee)" in space.program()


def test_a_scan_lists_every_sql_file_and_shows_no_sql(tmp_path: Path) -> None:
    for name, text in {
        "report.sql": REPORT,
        "script.SQL": "SELECT 'private;note'; SELECT 2",
        "empty.sql": "  ",
        "write.sql": "DELETE FROM app.lines",
        "end.sql": "SELECT 1 END; DROP TABLE app.lines",
        "model.sql": "SELECT qty FROM {{ ref('lines') }}",
        "notes.txt": "SELECT 1",
        "old/deep.sql": "SELECT 1",
        ".git/hook.sql": "SELECT 1",
        "target/built.sql": "SELECT 1",
    }.items():
        path = tmp_path / name
        path.parent.mkdir(exist_ok=True)
        path.write_text(text, encoding="utf-8")
    (tmp_path / "bytes.sql").write_bytes(b"SELECT '\xff'")

    def scan(*options: str) -> Any:
        run = cli.run("import", "scan", tmp_path, "--format", "json", *options)
        assert (run.code, run.err, run.json["errors"]) == (0, b"", [])
        assert "private;note" not in run.text
        return run.json

    undetermined = scan()
    assert undetermined["diagnostics"] == []
    assert {item["status"] for item in undetermined["files"]} == {
        "dialect_required",
        "excluded",
        "sql_empty",
        "sql_template",
        "unreadable",
    }
    listed = scan("--dialect", "postgres")
    found = {
        item["path"]: (item["status"], item["queries"]) for item in listed["files"]
    }
    assert found == {
        ".git": ("excluded", None),
        "bytes.sql": ("unreadable", None),
        "empty.sql": ("sql_empty", None),
        "end.sql": ("sql_syntax", None),
        "model.sql": ("sql_template", None),
        "old/deep.sql": ("parsed_unbound", 1),
        "report.sql": ("parsed_unbound", 1),
        "script.SQL": ("sql_multiple", 2),
        "target/built.sql": ("parsed_unbound", 1),
        "write.sql": ("sql_not_query", None),
    }
    assert [item["path"] for item in listed["files"]] == sorted(found)
    places = {
        item["path"]: (item["code"], item["line"], item["column"])
        for item in listed["diagnostics"]
    }
    # The parser stops at the END without an error of its own.
    assert places == {
        "empty.sql": ("PIE-M1002", 1, 1),
        "end.sql": ("PIE-M1001", 1, 10),
        "model.sql": ("PIE-M1002", 1, 17),
        "write.sql": ("PIE-M1002", 1, 1),
    }
    # The build directories of a dbt project hold no report of their own.
    (tmp_path / "dbt_project.yml").write_text("name: trial\n", encoding="utf-8")
    assert {"path": "target", "status": "excluded"}.items() <= next(
        item for item in scan()["files"] if item["path"].startswith("target")
    ).items()
    text = cli.run("import", "scan", tmp_path, "--dialect", "postgres")
    assert text.code == 0 and "private;note" not in text.text
    assert "script.SQL: sql_multiple (2 queries)\n" in text.text
    assert "end.sql: sql_syntax\n  end.sql:1:10 PIE-M1001 error: " in text.text
    one = cli.run("import", "scan", tmp_path / "report.sql", "--dialect", "postgres")
    assert one.code == 0 and one.text.endswith("report.sql: parsed_unbound (1 query)\n")
    for refused in ("notes.txt", "absent"):
        run = cli.run("import", "scan", tmp_path / refused)
        assert (run.code, run.out) == (2, b"")
        assert run.err.startswith(b"pietto import scan: error: input_path: ")


def test_a_scan_refuses_a_comment_that_duckdb_ends_at_a_carriage_return(
    tmp_path: Path,
) -> None:
    path = tmp_path / "report.sql"
    for ending, dialect, status, queries, places in [
        ("\r", "duckdb", "sql_conditional_comment", None, [("PIE-M1002", 1, 11)]),
        ("\r\n", "duckdb", "sql_multiple", 2, []),
        ("\r", "postgres", "sql_multiple", 2, []),
    ]:
        path.write_bytes(f"SELECT 1; -- note{ending}SELECT 2".encode())
        run = cli.run(
            *("import", "scan", path, "--dialect", dialect, "--format", "json")
        )
        [file] = run.json["files"]
        assert (file["status"], file["queries"]) == (status, queries)
        found = run.json["diagnostics"]
        assert [(d["code"], d["line"], d["column"]) for d in found] == places


@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
def test_a_scan_ends_with_its_answer_in_a_limited_address_space(tmp_path: Path) -> None:
    """The parser asks for a stack of 32 MiB, and the limit counts it whole. A stack that
    takes nearly all the room leaves its thread no heap, and the process ends."""
    (tmp_path / "long.sql").write_text(f"SELECT qty{' + 1' * 1015} FROM app.lines")
    scan = ("import", "scan", tmp_path, "--dialect", "postgres")
    done = subprocess.run(
        [sys.executable, "-c", cli.in_room(40), *scan], capture_output=True
    )
    assert (done.returncode, done.stderr) == (0, b"")
    assert done.stdout.startswith(b"long.sql: ")


@pytest.mark.skipif(sys.platform != "linux", reason="Linux takes any bytes as a name")
def test_a_scan_that_stops_names_the_directory(tmp_path: Path) -> None:
    deep = tmp_path / "reports" / "old"
    deep.mkdir(parents=True)

    def stops(message: str, path: Path) -> None:
        run = cli.run("import", "scan", tmp_path, "--format", "json")
        [error] = run.json["errors"]
        assert (run.code, error["kind"]) == (2, "input_path")
        assert message in error["message"] and error["path"] == os.fspath(path)

    name = os.fsencode(deep) + b"/caf\xe9.sql"
    with open(name, "wb"):
        pass
    stops("not UTF-8 text: caf\ufffd.sql.", deep)
    os.unlink(name)
    below = deep
    for _ in range(31):
        below /= "d"
    below.mkdir(parents=True)
    stops("more than 32 levels", below)
    if os.geteuid():
        deep.chmod(0)
        try:
            stops("could not be read", deep)
        finally:
            deep.chmod(0o700)


@pytest.mark.skipif(os.name == "nt", reason="a link needs a privilege on Windows")
def test_a_scan_follows_no_link(tmp_path: Path) -> None:
    (tmp_path / "report.sql").write_text(REPORT, encoding="utf-8")
    (tmp_path / "link.sql").symlink_to("report.sql")
    (tmp_path / "again").symlink_to(tmp_path)
    files = cli.run("import", "scan", tmp_path, "--format", "json").json["files"]
    assert {item["path"]: item["status"] for item in files} == {
        "again": "not_regular",
        "link.sql": "not_regular",
        "report.sql": "dialect_required",
    }


def test_a_comparison_tells_missing_evidence_from_unaffected_keys(
    tmp_path: Path,
) -> None:
    before = example("postgres")
    selector = before["sources"][0]["selector"]
    key = {"selector": selector, "fields": ["order_id", "qty"]}
    other = {"selector": selector, "fields": ["order_id"]}
    names = ("before.json", "after.json", "keys.json")

    def compare(after: Any, keys: Any = None) -> cli.Run:
        documents = (before, after, keys)[: 2 if keys is None else 3]
        for name, document in zip(names, documents):
            text = document if isinstance(document, str) else json.dumps(document)
            (tmp_path / name).write_text(text, encoding="utf-8")
        return cli.run(
            "import", "compare-contracts", *names[: len(documents)], cwd=tmp_path
        )

    def changed(edit: Callable[[Any], object]) -> Any:
        document = json.loads(json.dumps(before))
        edit(document)
        return document

    def refused(after: Any, part: str, keys: Any = None) -> None:
        run = compare(after, keys)
        assert (run.code, run.out) == (2, b"")
        assert run.err.startswith(b"pietto import compare-contracts: error: ")
        file = "keys.json" if keys else "after.json"
        assert part in run.err.decode() and "contract_" not in part, run.err
        assert run.err.decode().endswith(f" (path: {file})\n"), run.err

    same = compare(before)
    assert (same.code, same.err) == (0, b"")
    assert same.json["format"] == "pietto.contract-comparison.v1"
    assert (same.json["changed"], same.json["key_evidence"]) == (False, "unknown")
    assert compare(before, [other, key]).json["affected_keys"] == []

    def widen(document: Any) -> None:
        domain = document["sources"][0]["fields"][1]["representation"]["domain"]
        domain["max"] = "1234"

    bounds = compare(changed(widen), [other, key])
    assert bounds.code == 0 and "1234" not in bounds.text
    assert bounds.json["affected_keys"] == [key]
    [field] = bounds.json["sources"][0]["fields"]
    assert field["representation_changes"] == ["domain"]
    huge = json.dumps(changed(widen)).replace('"1234"', "18446744073709551616")
    refused(huge, "write the bounds of a range as text")

    def rename(document: Any) -> None:
        fields = document["sources"][0]["fields"]
        fields[1]["column"] = "counted"
        fields[1]["representation"]["storage"]["kind"] = "pg_int4"
        fields[1]["representation"]["nullable"] = True
        fields[2]["name"] = "cents"

    report = compare(changed(rename), [other, key]).json
    assert report["affected_keys"] == [key]
    fields = report["sources"][0]["fields"]
    assert fields[0]["before"]["column"] == "qty"
    assert fields[0]["representation_changes"] == ["nullable", "storage"]
    assert [item["status"] for item in fields[1:]] == ["removed", "added"]
    for edit in (
        lambda d: d.update(sources=[]),
        lambda d: d["target"].update(release="17.0"),
    ):
        affected = compare(changed(edit), [other, key]).json["affected_keys"]
        assert affected == [other, key]
    for keys in (
        [key, key],
        [{"selector": selector, "fields": ["unknown"]}],
        [{"selector": selector, "fields": [7]}],
        [{"selector": {**selector, "kind": "query"}, "fields": ["qty"]}],
    ):
        refused(before, "The keys are no JSON list", keys)
    refused(before, "no JSON document", "[")

    def twice(document: Any) -> None:
        document["sources"][0]["fields"][0]["name"] = "qty"

    refused(changed(twice), "two fields with one name")
    refused(changed(lambda d: d["sources"][0]["fields"].reverse()), "ordinals 0, 1, 2")
    refused(changed(lambda d: d["sources"].append(d["sources"][0])), "one selector")
    refused(changed(lambda d: d.pop("environment")), "no pietto.emission-contract.v1")
    refused('{"format":1,"format":2}', "no JSON document with distinct keys")
    before, whole = {}, before
    run = compare(whole)
    assert run.code == 2 and run.err.endswith(b" (path: before.json)\n")
    before = whole
    # Two targets have their own storages, and each key is affected.
    other_target = compare(example("mysql"), [key]).json
    assert other_target["target_after"]["family"] == "mysql"
    assert other_target["affected_keys"] == [key]
    missing = cli.run("import", "compare-contracts", "none.json", "none.json")
    assert (missing.code, missing.out) == (2, b"")
    assert missing.err.startswith(
        b"pietto import compare-contracts: error: file_read: "
    )


def test_a_comparison_keeps_arrow_columns_that_differ_in_case(tmp_path: Path) -> None:
    contract = example("duckdb")
    second = json.loads(json.dumps(contract["sources"][0]["fields"][0]))
    second.update(ordinal=1, name="previous", column="WAIT_MINUTES")
    contract["sources"][0]["fields"].append(second)
    path = tmp_path / "arrow.json"
    path.write_text(json.dumps(contract), encoding="utf-8")
    assert not cli.run("import", "compare-contracts", path, path).json["changed"]


def results(root: Path, *options: str) -> cli.Run:
    return cli.run("import", "compare-results", *options, cwd=root)


def result_contract(root: Path) -> tuple[str, ...]:
    """The options that type a CSV file with the columns id, total, note, at and seen."""
    contract = example("postgres")
    [fields] = [source["fields"] for source in contract["sources"][:1]]
    text = {"kind": "text", "max_characters": 20, "encoding": "UTF8"}
    text |= {"collation": "C", "padding": "none"}
    types = {
        "id": ({"kind": "pg_int8"}, fields[0]["representation"]["domain"]),
        "total": (
            {"kind": "pg_numeric", "precision": 12, "scale": 2},
            {"kind": "decimal", "precision": 12, "scale": 2},
        ),
        "note": ({"kind": "pg_text"}, text),
        "at": (
            {"kind": "pg_timestamp", "fractional_seconds": 6},
            {"kind": "timestamp"},
        ),
        "seen": (
            {"kind": "pg_timestamptz", "fractional_seconds": 6},
            {"kind": "instant"},
        ),
    }
    contract["sources"][0]["selector"]["name"] = "report"
    contract["sources"][0]["fields"] = [
        {
            "ordinal": ordinal,
            "name": f"field_{name}",
            "column": name,
            "representation": {"storage": storage, "nullable": True, "domain": domain},
        }
        for ordinal, (name, (storage, domain)) in enumerate(types.items())
    ]
    (root / "result.json").write_text(json.dumps(contract), "utf-8")
    return ("--emission-contract", "result.json", "--source", "report")


def test_two_csv_results_compare_as_bags(tmp_path: Path) -> None:
    types = result_contract(tmp_path)
    write = {
        "a.csv": 'id,total,note,at\n1,1.50,"a, ""b""",2026-01-02 03:04:05\n2,,"",\n2,,"",\n',
        "b.csv": 'id,total,note,at\r\n2,,"",\r\n1,1.5000,"a, ""b""",2026-01-02T03:04:05.000\r\n2,,"",\r\n',
        "c.csv": 'id,total,note,at\n1,1.51,"a, ""b""",2026-01-02 03:04:05\n2,,"",\n2,,,\n',
    }
    for name, text in write.items():
        (tmp_path / name).write_bytes(text.encode())
    same = results(tmp_path, "a.csv", "b.csv", *types)
    assert (same.code, same.out, same.err) == (0, b"equal: 3 rows\n", b"")
    found = results(tmp_path, "a.csv", "c.csv", *types)
    line = b"different: 2 of 3 rows only in A, 2 of 3 rows only in B\n"
    assert (found.code, found.out, found.err) == (1, line, b"")
    shown = results(tmp_path, "a.csv", "c.csv", *types, "--samples", "3")
    assert (shown.code, shown.err) == (1, b"")
    assert shown.out.decode().splitlines()[1:] == [
        r'only in A: id=1, total=1.5, note="a, \"b\"", at=2026-01-02 03:04:05.000000',
        r'only in B: id=1, total=1.51, note="a, \"b\"", at=2026-01-02 03:04:05.000000',
        "only in B: id=2, total=None, note=None, at=None",
    ]


def test_a_result_comparison_in_json(tmp_path: Path) -> None:
    types = result_contract(tmp_path)
    (tmp_path / "a.csv").write_text("id,note\n1,x\n1,x\n2,\n", "utf-8")
    (tmp_path / "b.csv").write_text("id,note\n2,\n", "utf-8")
    run = results(
        tmp_path, "a.csv", "b.csv", *types, "--samples", "9", "--format", "json"
    )
    assert (run.code, run.err) == (1, b"")
    assert run.json == {
        "format": "pietto.import.v1",
        "command": "compare-results",
        "ok": False,
        "a": {"path": "a.csv", "rows": 3, "only": 2},
        "b": {"path": "b.csv", "rows": 1, "only": 0},
        "columns": [
            {"a": "id", "b": "id", "type": "Number"},
            {"a": "note", "b": "note", "type": "Text"},
        ],
        "rounded": [],
        "samples": [{"only_in": "a", "count": 2, "values": ["1", "x"]}],
        "diagnostics": [],
        "errors": [],
    }


def test_an_average_compares_after_rounding_and_the_output_says_so(
    tmp_path: Path,
) -> None:
    types = result_contract(tmp_path)
    write = {
        "a.csv": "id,total\n1,0.33333333333333333333\n2,-2.5\n3,\n",
        "c.csv": "id,total\n1,0.333333333333\n3,\n2,-2.500000000000\n",
        "d.csv": "id,total\n1,0.333333333334\n3,\n2,-2.5\n",
    }
    for name, text in write.items():
        (tmp_path / name).write_text(text, "utf-8")
    places = ("--decimal-places", "total=12")
    assert results(tmp_path, "a.csv", "c.csv", *types).code == 1
    same = results(tmp_path, "a.csv", "c.csv", *types, *places)
    line = "column 2: total rounded to 12 decimal places in A and in B\n"
    assert (same.code, same.out.decode()) == (
        0,
        "equal after rounding: 3 rows\n" + line,
    )
    other = results(tmp_path, "a.csv", "d.csv", *types, *places)
    first = "different after rounding: 1 of 3 rows only in A, 1 of 3 rows only in B\n"
    assert (other.code, other.out.decode()) == (1, first + line)
    document = results(
        tmp_path, "a.csv", "c.csv", *types, *places, "--format", "json"
    ).json
    assert document["ok"] is True
    assert document["rounded"] == [{"column": "total", "decimal_places": 12}]
    for wrong, kind in [
        (("--decimal-places", "sum=2"), "result_columns"),
        (("--decimal-places", "note=2"), "result_columns"),
        ((*places, "--decimal-places", "total=2"), "usage"),
    ]:
        (tmp_path / "n.csv").write_text("total,note\n1,x\n", "utf-8")
        run = results(tmp_path, "n.csv", "n.csv", *types, *wrong, "--format", "json")
        assert run.code == 2 and run.json["errors"][0]["kind"] == kind, wrong
    for text in ("total", "total=", "=2", "total=39", "total=-1"):
        run = results(tmp_path, "a.csv", "c.csv", *types, "--decimal-places", text)
        assert run.code == 2 and b"NAME=N" in run.err, text


def test_a_result_that_does_not_compare_is_an_input_error(tmp_path: Path) -> None:
    types = result_contract(tmp_path)
    for name, text in {
        "a.csv": "id,note\n1,x\n",
        "wide.csv": "id,note,total\n1,x,2\n",
        "swapped.csv": "note,id\nx,1\n",
        "unknown.csv": "id,other\n1,x\n",
        "bare.csv": "7,secret\n8,y\n",
        "bad.csv": "id,note\nsecret,x\n",
        "short.csv": "id,note\nsecret\n",
        "a.txt": "id,note\n1,x\n",
    }.items():
        (tmp_path / name).write_text(text, "utf-8")
    for arguments, kind in [
        (("a.csv", "a.csv"), "usage"),
        (("a.csv", "a.csv", *types[:2]), "usage"),
        (("a.csv", "a.csv", *types[:3], "missing"), "emission_contract_read"),
        (("a.csv", "wide.csv", *types), "result_columns"),
        (("a.csv", "swapped.csv", *types), "result_columns"),
        (("a.csv", "unknown.csv", *types), "result_columns"),
        (("a.csv", "bare.csv", *types), "result_columns"),
        (("a.csv", "bad.csv", *types), "result_value"),
        (("a.csv", "short.csv", *types), "file_read"),
        (("a.csv", "a.txt", *types), "file_read"),
        (("a.csv", "missing.csv", *types), "file_read"),
        (("a.csv", ".", *types), "file_read"),
    ]:
        run = results(tmp_path, *arguments, "--format", "json")
        assert (run.code, run.err) == (2, b""), (arguments, run.text)
        [error] = run.json["errors"]
        assert error["kind"] == kind, (arguments, error)
        assert not run.json["ok"] and b"secret" not in run.out
    bare = results(tmp_path, "bare.csv", "a.csv", *types)
    assert (bare.code, bare.out) == (2, b"") and b"secret" not in bare.err
    assert b"Column 1 of the header is no column of the contract" in bare.err
    many = results(tmp_path, "a.csv", "a.csv", *types, "--samples", "1001")
    assert many.code == 2 and b"from 0 to 1000" in many.err


def test_an_arrow_result_compares_with_a_csv_file_by_position(tmp_path: Path) -> None:
    pa = pytest.importorskip("pyarrow", reason="it writes the Arrow files")
    types = result_contract(tmp_path)
    (tmp_path / "a.csv").write_text('id,note\n1,x\n2,\n3,""\n', "utf-8")
    table = pa.table(
        {
            "?column?": pa.array([3, 1, 2], pa.int32()),
            "note": pa.array(["", "x", None]).dictionary_encode(),
        }
    )
    with pa.ipc.new_file(tmp_path / "b.arrow", table.schema) as writer:
        writer.write_table(table)
    with pa.ipc.new_stream(tmp_path / "b.arrows", table.schema) as writer:
        writer.write_table(table)
    for name in ("b.arrow", "b.arrows"):
        run = results(tmp_path, "a.csv", name, *types)
        text = "equal: 3 rows\ncolumn 1: id in A, ?column? in B\n"
        assert (run.code, run.out.decode(), run.err) == (0, text, b"")
    options = pa.ipc.IpcWriteOptions(compression="zstd")
    with pa.ipc.new_file(tmp_path / "c.arrow", table.schema, options=options) as writer:
        writer.write_table(table)
    packed = results(tmp_path, "c.arrow", "b.arrow")
    assert packed.code == 2 and b"without compression" in packed.err


def test_floats_of_two_arrow_results(tmp_path: Path) -> None:
    pa = pytest.importorskip("pyarrow", reason="it writes the Arrow files")

    def write(name: str, *values: float | None) -> None:
        table = pa.table({"x": pa.array(values, pa.float64())})
        with pa.ipc.new_file(tmp_path / name, table.schema) as writer:
            writer.write_table(table)

    write("a.arrow", -0.0, None, 0.1)
    write("b.arrow", 0.1, 0.0, None)
    write("c.arrow", 0.1, float("nan"), None)
    assert results(tmp_path, "a.arrow", "b.arrow").code == 0
    refused = results(tmp_path, "a.arrow", "c.arrow")
    assert (refused.code, refused.out) == (2, b"")
    assert b"result_value: Column x holds a Float that is NaN" in refused.err


def test_a_parquet_result_compares_with_an_arrow_one(tmp_path: Path) -> None:
    pa = pytest.importorskip("pyarrow", reason="it writes the Arrow file")
    duckdb = pytest.importorskip("duckdb", reason="it writes the Parquet file")
    from decimal import Decimal

    folder = tmp_path / "year=2026"
    folder.mkdir()
    rows = "(VALUES (1::BIGINT, 1.50::DECIMAL(12,2), 'x'), (2, NULL, '')) t(id, total, note)"
    for name, where in (("a", "true"), ("empty", "false")):
        target = str(folder / f"{name}.parquet").replace("'", "''")
        duckdb.connect().execute(
            f"COPY (SELECT * FROM {rows} WHERE {where}) TO '{target}' (FORMAT parquet)"
        )
    table = pa.table(
        {
            "id": pa.array([2, 1]),
            "total": pa.array([None, Decimal("1.5000")], pa.decimal128(20, 4)),
            "note": pa.array(["", "x"]),
        }
    )
    for name, part in (("b", table), ("none", table.slice(0, 0))):
        with pa.ipc.new_file(tmp_path / f"{name}.arrow", table.schema) as writer:
            writer.write_table(part)
    a, empty = "year=2026/a.parquet", "year=2026/empty.parquet"
    assert results(tmp_path, a, "b.arrow").out == b"equal: 2 rows\n"
    assert results(tmp_path, empty, "none.arrow").out == b"equal: 0 rows\n"
    found = results(tmp_path, a, empty)
    line = b"different: 2 of 2 rows only in A, 0 of 0 rows only in B\n"
    assert (found.code, found.out) == (1, line)


def test_instants_compare_as_points_in_time_in_each_format(tmp_path: Path) -> None:
    pa = pytest.importorskip("pyarrow", reason="it writes the Arrow and Parquet files")
    pq = pytest.importorskip("pyarrow.parquet")
    types = result_contract(tmp_path)
    (tmp_path / "a.csv").write_text(
        "seen\n2024-03-10 07:00:00.5+00\n1969-12-31 18:59:59.999999-05\n\n", "utf-8"
    )
    micros = pa.array([1_710_054_000_500_000, -1, None])
    names = ["a.csv"]
    for unit, scale in (("us", 1), ("ns", 1000)):
        for zone in ("UTC", "America/New_York"):
            ticks = pa.array([v.as_py() and v.as_py() * scale for v in micros])
            table = pa.table({"seen": ticks.cast(pa.timestamp(unit, zone))})
            name = f"{unit}-{zone[:3]}"
            pq.write_table(table, tmp_path / f"{name}.parquet")
            with pa.ipc.new_file(tmp_path / f"{name}.arrow", table.schema) as writer:
                writer.write_table(table)
            names += [f"{name}.parquet", f"{name}.arrow"]
    for name in names:
        run = results(tmp_path, names[0], name, *types)
        assert (run.code, run.out, run.err) == (0, b"equal: 3 rows\n", b""), name
    # The same digits without an offset are no point in time, and Python drops such a small one.
    for offset in ("", "+00:00:00.000001", "+00:00:00,000001"):
        text = f'seen\n"2024-03-10 07:00:00.5{offset}"\n'
        (tmp_path / "b.csv").write_text(text, "utf-8")
        run = results(tmp_path, "a.csv", "b.csv", *types)
        assert (run.code, run.out) == (2, b"")
        assert b"result_value: Column seen holds no Instant in row 1." in run.err


def test_a_parquet_column_that_duckdb_changes_is_refused(tmp_path: Path) -> None:
    pa = pytest.importorskip("pyarrow", reason="it writes the files")
    pq = pytest.importorskip("pyarrow.parquet")
    from decimal import Decimal

    class Period(pa.ExtensionType):
        def __init__(self, freq: str) -> None:
            self.freq = freq
            super().__init__(pa.int64(), "test.period")

        def __arrow_ext_serialize__(self) -> bytes:
            return self.freq.encode()

    def write(name: str, column: Any, **options: Any) -> str:
        pq.write_table(pa.table({"x": column}), tmp_path / name, **options)
        return name

    # Each pair differs only in what DuckDB drops, so that it reads one value from both files.
    wide = [Decimal("1234567890123456789012345.12345678901234" + d) for d in "12"]
    nanos = [1_700_000_000_123_456_001, 1_700_000_000_123_456_999]
    pairs = [
        ([pa.array([value]) for value in wide], {}, b"more than 38 digits"),
        (
            [pa.array([value], pa.timestamp("ns")) for value in nanos],
            {"use_deprecated_int96_timestamps": True},
            b"INT96",
        ),
        # Parquet holds the number 1000 for both, without the unit.
        ([pa.array([1000], pa.duration(u)) for u in ("s", "ms")], {}, b"a duration"),
        (
            [
                pa.array([1000, 1000], pa.duration(u)).dictionary_encode()
                for u in ("s", "ms")
            ],
            {},
            b"a duration",
        ),
        # The month 648 and the day 648.
        (
            [
                pa.ExtensionArray.from_storage(Period(freq), pa.array([648]))
                for freq in "MD"
            ],
            {},
            b"has a type that is not compared",
        ),
    ]
    for columns, options, why in pairs:
        a, b = (
            write(f"{side}.parquet", column, **options)
            for side, column in zip("ab", columns, strict=True)
        )
        run = results(tmp_path, a, b)
        assert (run.code, run.out) == (2, b""), run.text
        assert b"result_columns: Column x " in run.err and why in run.err
    # 38 digits compare by value, and a column that holds only NULL with every kind.
    exact = pa.array([Decimal("9" * 36 + ".25"), None], pa.decimal256(38, 2))
    a, b = (
        write("a.parquet", exact),
        write("b.parquet", exact.cast(pa.decimal128(38, 2))),
    )
    assert results(tmp_path, a, b).out == b"equal: 2 rows\n"
    a = write("a.parquet", pa.nulls(2))
    for column in (pa.nulls(2), pa.array([None, None], pa.string())):
        assert results(tmp_path, a, write("b.parquet", column)).code == 0
    assert results(tmp_path, a, write("b.parquet", pa.array(["", None]))).code == 1


def test_a_comparison_ends_when_it_is_interrupted(tmp_path: Path) -> None:
    pa = pytest.importorskip("pyarrow", reason="it writes the file")
    from pietto.cli import main

    # Less than 1 KB, and most of a minute to read.
    schema = pa.schema([("x", pa.null())])
    path = tmp_path / "a.arrow"
    with pa.ipc.new_file(path, schema) as writer:
        writer.write_batch(pa.record_batch([pa.nulls(700_000_000)], schema=schema))
    timer = threading.Timer(0.5, _thread.interrupt_main)
    timer.start()
    start = time.monotonic()
    with pytest.raises(KeyboardInterrupt):
        main(["import", "compare-results", str(path), str(path)])
    assert time.monotonic() - start < 10


# ---- the rule table: TPC-H as its text is published, with the schema before each table

TABLES = {
    "customer": "c_custkey c_name:t c_address:t c_nationkey c_phone:t c_acctbal:m "
    "c_mktsegment:t c_comment:t",
    "orders": "o_orderkey o_custkey o_orderstatus:t o_totalprice:m o_orderdate:d "
    "o_orderpriority:t o_clerk:t o_shippriority o_comment:t",
    "lineitem": "l_orderkey l_partkey l_suppkey l_linenumber l_quantity:m "
    "l_extendedprice:m l_discount:m l_tax:m l_returnflag:t l_linestatus:t "
    "l_shipdate:d l_commitdate:d l_receiptdate:d l_shipinstruct:t l_shipmode:t",
    "nation": "n_nationkey n_name:t n_regionkey",
    "region": "r_regionkey r_name:t",
    "part": "p_partkey p_name:t p_brand:t p_type:t p_size p_container:t",
}
KEYS = {
    "customer": "c_custkey",
    "orders": "o_orderkey",
    "lineitem": "l_orderkey, l_linenumber",
    "nation": "n_nationkey",
    "region": "r_regionkey",
    "part": "p_partkey",
}
SCHEMA = {"postgres": "public", "mysql": "tpch", "duckdb": "arrow", "sqlite": "main"}
# A report names a table alone there.
BARE = ("duckdb", "sqlite")
# The storage of a number, a text, an amount and a day, and the text's encoding and collation.
STORAGE = {
    "postgres": ("pg_int8", "pg_text", "pg_numeric", "pg_date", "UTF8", "C"),
    "mysql": (
        *("my_bigint", "my_varchar", "my_decimal", "my_date"),
        *("utf8mb4", "utf8mb4_0900_bin"),
    ),
    "duckdb": (
        *("arrow_int64", "arrow_string", "arrow_decimal128", "arrow_date32"),
        *("UTF8", "C"),
    ),
    "sqlite": (
        *("sqlite_integer", "sqlite_text", "sqlite_decimal_real", "sqlite_date_text"),
        *("UTF-8", "BINARY"),
    ),
}


def tpch_contract(
    dialect: str,
    tables: list[str],
    collation: str | None = None,
    money: str | None = None,
) -> str:
    """The project contract of `examples/projects`, over TPC-H tables."""
    base = json.loads((EXAMPLES / dialect / "contract.json").read_text("utf-8"))
    number, text, amount, day, encoding, binary = STORAGE[dialect]
    decimal = {"kind": "decimal", "precision": 15, "scale": 2}
    size = {} if dialect == "sqlite" else {"precision": 15, "scale": 2}
    kinds: dict[str, tuple[dict[str, object], dict[str, object]]] = {
        "": (
            {"kind": number},
            {"kind": "int_range", "min": "0", "max": "9223372036854775807"},
        ),
        "t": (
            {"kind": text, **({"length": 200} if dialect == "mysql" else {})},
            {
                "kind": "text",
                "max_characters": 200,
                "encoding": encoding,
                "collation": collation or binary,
                "padding": "NO PAD",
            },
        ),
        "m": ({"kind": money or amount, **size}, decimal),
        "d": ({"kind": day}, {"kind": "date"}),
    }
    if money == "sqlite_real":
        domain: dict[str, object] = {"kind": "finite_float", "format": "binary64"}
        kinds["m"] = ({"kind": money}, domain)
    sources = []
    for table in tables:
        fields = []
        for ordinal, field in enumerate(TABLES[table].split()):
            name, _, kind = field.partition(":")
            storage, domain = kinds[kind]
            fields.append(
                {
                    "ordinal": ordinal,
                    "name": name,
                    "column": name,
                    "representation": {
                        "storage": storage,
                        "nullable": False,
                        "domain": domain,
                    },
                }
            )
        sources.append(
            {
                "selector": {"module": "main.pietto", "kind": "source", "name": table},
                "relation": {"namespace": SCHEMA[dialect], "name": table},
                "scan": base["sources"][0]["scan"],
                "fields": fields,
                "premises": [
                    {"key": key, "scope": "source", "value": True}
                    for key in ("row_domain_matches", "read_only_object")
                ],
            }
        )
    return json.dumps({**base, "sources": sources})


def tpch_schema(dialect: str, tables: list[str]) -> str:
    """A dump of the tables with their primary keys."""
    text = "varchar(200)" if dialect == "mysql" else "text"
    types = {"": "bigint", "t": text, "m": "numeric(15,2)", "d": "date"}
    if dialect == "sqlite":
        types = {"": "INTEGER", "t": "TEXT", "m": "REAL", "d": "TEXT"}
    strict = " STRICT" if dialect == "sqlite" else ""
    statements = []
    for table in tables:
        fields = [field.partition(":") for field in TABLES[table].split()]
        columns = [f"{name} {types[kind]} NOT NULL" for name, _, kind in fields]
        columns.append(f"PRIMARY KEY ({KEYS[table]})")
        body = ",\n  ".join(columns)
        name = f"{table}" if dialect in BARE else f"{SCHEMA[dialect]}.{table}"
        statements.append(f"CREATE TABLE {name} (\n  {body}\n){strict};\n")
    return "".join(statements)


def convert_tpch(
    tmp_path: Path,
    dialect: str,
    sql: str,
    *options: str,
    keys: bool = True,
    collation: str | None = None,
    money: str | None = None,
) -> cli.Run:
    """Convert `sql`, whose `@table` names stand for the tables of the dialect's schema."""
    tables = [name for name in TABLES if f"@{name}" in sql]
    text = sql.replace("@", "" if dialect in BARE else f"{SCHEMA[dialect]}.")
    (tmp_path / "report.sql").write_text(text, encoding="utf-8")
    contract = tpch_contract(dialect, tables, collation, money)
    (tmp_path / "contract.json").write_text(contract, encoding="utf-8")
    schema = tpch_schema(dialect, tables)
    (tmp_path / "schema.sql").write_text(schema, encoding="utf-8")
    named = ("--from", "schema.sql") if keys else ()
    return cli.run(
        *("import", "convert", "report.sql", "--dialect", dialect),
        *("--database", "warehouse" if dialect == "postgres" else SCHEMA[dialect]),
        *("--emission-contract", "contract.json", "--name", "report"),
        *("--output", "converted", "--format", "json", *named, *options),
        cwd=tmp_path,
    )


REVENUE = "sum(l_extendedprice * (1 - l_discount))"
TPCH = {
    "q01": f"""select l_returnflag, l_linestatus, sum(l_quantity) as sum_qty,
    sum(l_extendedprice) as sum_base_price, {REVENUE} as sum_disc_price,
    sum(l_extendedprice * (1 - l_discount) * (1 + l_tax)) as sum_charge,
    avg(l_quantity) as avg_qty, avg(l_extendedprice) as avg_price,
    avg(l_discount) as avg_disc, count(*) as count_order
from @lineitem
where l_shipdate <= date '1998-12-01' - interval '90' day
group by l_returnflag, l_linestatus
order by l_returnflag, l_linestatus;
""",
    "q04": """select o_orderpriority, count(*) as order_count
from @orders
where o_orderdate >= date '1993-07-01'
    and o_orderdate < date '1993-07-01' + interval '3' month
    and exists (select * from @lineitem
        where l_orderkey = o_orderkey and l_commitdate < l_receiptdate)
group by o_orderpriority
order by o_orderpriority;
""",
    "q06": """select sum(l_extendedprice * l_discount) as revenue
from @lineitem
where l_shipdate >= date '1994-01-01'
    and l_shipdate < date '1994-01-01' + interval '1' year
    and l_discount between 0.06 - 0.01 and 0.06 + 0.01
    and l_quantity < 24;
""",
    "q12": """select l_shipmode,
    sum(case when o_orderpriority = '1-URGENT' or o_orderpriority = '2-HIGH'
        then 1 else 0 end) as high_line_count,
    sum(case when o_orderpriority <> '1-URGENT' and o_orderpriority <> '2-HIGH'
        then 1 else 0 end) as low_line_count
from @orders, @lineitem
where o_orderkey = l_orderkey
    and l_shipmode in ('MAIL', 'SHIP')
    and l_commitdate < l_receiptdate
    and l_shipdate < l_commitdate
    and l_receiptdate >= date '1994-01-01'
    and l_receiptdate < date '1994-01-01' + interval '1' year
group by l_shipmode
order by l_shipmode;
""",
    "q13": """select c_count, count(*) as custdist
from (
    select c_custkey, count(o_orderkey)
    from @customer left outer join @orders on
        c_custkey = o_custkey and o_comment not like '%special%requests%'
    group by c_custkey
) as c_orders (c_custkey, c_count)
group by c_count
order by custdist desc, c_count desc;
""",
    "q14": f"""select 100.00 * sum(case when p_type like 'PROMO%'
        then l_extendedprice * (1 - l_discount) else 0 end)
    / {REVENUE} as promo_revenue
from @lineitem, @part
where l_partkey = p_partkey
    and l_shipdate >= date '1995-09-01'
    and l_shipdate < date '1995-09-01' + interval '1' month;
""",
    "q19": f"""select {REVENUE} as revenue
from @lineitem, @part
where (p_partkey = l_partkey and p_brand = 'Brand#12'
        and p_container in ('SM CASE', 'SM BOX', 'SM PACK', 'SM PKG')
        and l_quantity >= 1 and l_quantity <= 1 + 10 and p_size between 1 and 5
        and l_shipmode in ('AIR', 'AIR REG')
        and l_shipinstruct = 'DELIVER IN PERSON')
    or (p_partkey = l_partkey and p_brand = 'Brand#23'
        and p_container in ('MED BAG', 'MED BOX', 'MED PKG', 'MED PACK')
        and l_quantity >= 10 and l_quantity <= 10 + 10 and p_size between 1 and 10
        and l_shipmode in ('AIR', 'AIR REG')
        and l_shipinstruct = 'DELIVER IN PERSON');
""",
}
TIED = {
    "q03": f"""select l_orderkey, {REVENUE} as revenue, o_orderdate, o_shippriority
from @customer, @orders, @lineitem
where c_mktsegment = 'BUILDING' and c_custkey = o_custkey
    and l_orderkey = o_orderkey and o_orderdate < date '1995-03-15'
    and l_shipdate > date '1995-03-15'
group by l_orderkey, o_orderdate, o_shippriority
order by revenue desc, o_orderdate
limit 10;
""",
    "q10": f"""select c_custkey, c_name, {REVENUE} as revenue, c_acctbal, n_name,
    c_address, c_phone, c_comment
from @customer, @orders, @lineitem, @nation
where c_custkey = o_custkey and l_orderkey = o_orderkey
    and o_orderdate >= date '1993-10-01'
    and o_orderdate < date '1993-10-01' + interval '3' month
    and l_returnflag = 'R' and c_nationkey = n_nationkey
group by c_custkey, c_name, c_acctbal, c_phone, n_name, c_address, c_comment
order by revenue desc
limit 20;
""",
    "q18": """select c_name, c_custkey, o_orderkey, o_orderdate, o_totalprice,
    sum(l_quantity)
from @customer, @orders, @lineitem
where o_orderkey in (select l_orderkey from @lineitem
        group by l_orderkey having sum(l_quantity) > 300)
    and c_custkey = o_custkey and o_orderkey = l_orderkey
group by c_name, c_custkey, o_orderkey, o_orderdate, o_totalprice
order by o_totalprice desc, o_orderdate
limit 100;
""",
}

# A deliberate policy for the sample reports. SQL does not specify these choices.
TIE_KEYS = {
    "q03": ("l_orderkey", 0, 10),
    "q10": ("c_custkey", 0, 20),
    "q18": ("o_orderkey", 2, 100),
}


def spelled(dialect: str, sql: str) -> str:
    """The report as its dialect writes it: SQLite has no DATE literal, no INTERVAL and no column
    list after an alias, and computes 0.06 + 0.01 as 0.06999999999999999."""
    if dialect != "sqlite":
        return sql
    sql = re.sub(
        r"date '([0-9-]+)' ([+-]) interval '(\d+)' (\w+)", r"date('\1', '\2\3 \4')", sql
    )
    sql = re.sub(r"date ('[0-9-]+')", r"\1", sql)
    for old, new in [
        ("0.06 - 0.01", "0.05"),
        ("0.06 + 0.01", "0.07"),
        ("count(o_orderkey)\n", "count(o_orderkey) as c_count\n"),
        ("c_orders (c_custkey, c_count)", "c_orders"),
    ]:
        sql = sql.replace(old, new)
    return sql


@pytest.mark.parametrize("dialect", SCHEMA)
@pytest.mark.parametrize("report", TPCH)
def test_seven_tpch_reports_convert_without_an_edit(
    tmp_path: Path, dialect: str, report: str
):
    run = convert_tpch(tmp_path, dialect, spelled(dialect, TPCH[report]))
    assert run.code == 0, run.text
    module = (tmp_path / "converted" / "main.pietto").read_text(encoding="utf-8")
    # The converter writes what the formatter would.
    formatted = cli.run("fmt", "--check", "main.pietto", cwd=tmp_path / "converted")
    assert formatted.code == 0, module
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    rules = {c["rule"] for c in review["certificates"]}
    assert rules >= {"M01", "M04", "M06"}
    lines = module.splitlines()
    for c in review["certificates"]:
        (first, _), (last, end) = c["pietto"]["start"], c["pietto"]["end"]
        assert 1 <= first <= last <= len(lines) and end > 1, c


def test_postgres_report_exposes_the_scale_of_an_average(tmp_path: Path):
    contract = json.loads(tpch_contract("postgres", ["lineitem"]))
    space = Space(tmp_path, "postgres", contract)
    run = space.run(TPCH["q01"].replace("@", "public."))
    assert run.code == 0 and "quotient_places" in run.text
    review = json.loads(space.bytes("review.json"))
    assert review["equivalence"] == "unknown"
    avg = review["columns"][7]
    assert avg["label"] == "avg_price" and avg["type"]["parameters"]["scale"] == 12
    assert ("quotient_places", "postgres") in premises(tmp_path)

    # The original PostgreSQL AVG of 24716.00 over 240 lines keeps more digits.
    result = example("postgres")
    add_decimal(result, "avg_price", 38, 16)
    (tmp_path / "result.json").write_text(json.dumps(result), "utf-8")
    types = ("--emission-contract", "result.json", "--source", "lines")
    for name, value in [("a", "102.9833333333333333"), ("b", "102.983333333333")]:
        (tmp_path / f"{name}.csv").write_text(f"avg_price\n{value}\n", "utf-8")
    pair = ("a.csv", "b.csv", *types, "--format", "json")
    exact = results(tmp_path, *pair)
    assert exact.code == 1 and exact.json["rounded"] == []
    rounded = results(tmp_path, *pair, "--decimal-places", "avg_price=12")
    assert rounded.code == 0
    assert rounded.json["rounded"] == [{"column": "avg_price", "decimal_places": 12}]


@pytest.mark.parametrize("dialect", SCHEMA)
@pytest.mark.parametrize("report", TIED)
def test_a_limit_over_ties_is_refused_at_its_order(
    tmp_path: Path, dialect: str, report: str
):
    run = convert_tpch(tmp_path, dialect, spelled(dialect, TIED[report]))
    assert run.code == 1, run.text
    [found] = run.json["diagnostics"]
    assert found["code"] == "PIE-S2389"
    assert found["construct"] in ("ORDER BY item", "LIMIT")
    assert not (tmp_path / "converted").exists()
    # The suggested SQL positions follow GROUP BY, skipping keys already in ORDER BY.
    positions = {"q03": (1, 4), "q10": (1, 2, 4, 7, 5, 6, 8), "q18": (1, 2, 3)}
    suffix = "".join(f", {i} ASC" for i in positions[report])
    assert f"`{suffix}`" in found["suggestion"]
    chosen = TIED[report].replace("\nlimit", suffix + "\nlimit")
    reviewed = convert_tpch(tmp_path, dialect, spelled(dialect, chosen))
    assert reviewed.code == 0, reviewed.text


def test_no_position_is_suggested_for_an_unselected_group_key(tmp_path: Path):
    sql = """select o_orderdate, count(*) as n from @orders
             group by o_orderdate, o_custkey order by n desc limit 5"""
    run = convert_tpch(tmp_path, "postgres", sql)
    assert run.codes == ["PIE-S2389"], run.text
    assert "SELECT positions" not in run.json["diagnostics"][0]["suggestion"]
    assert not (tmp_path / "converted").exists()


SORTED_GROUPS = """select count(*) as n from @lineitem
group by l_orderkey order by max(l_quantity) desc"""


@pytest.mark.parametrize("dialect", SCHEMA)
def test_a_report_orders_by_a_total_behind_its_outputs(tmp_path: Path, dialect: str):
    sql = """select o_custkey from @orders group by o_custkey
             order by sum(o_totalprice) desc, o_custkey limit 2"""
    run = convert_tpch(tmp_path, dialect, sql)
    assert run.code == 0, run.text
    module = (tmp_path / "converted/main.pietto").read_text("utf-8")
    assert "order_key = sum(o_totalprice)" in module
    assert "    select:\n        o_custkey\n    order by order_key desc" in module


def report_rows():
    """120 equal revenues, a customer with no orders and some discounted lines."""
    yield "nation", (1, "Norway", 1)
    yield "part", (1, "blue", "Brand#12", "PROMO blue", 1, "SM BOX")
    yield "part", (2, "red", "Brand#23", "BASIC red", 9, "MED BOX")
    for i in range(121, 0, -1):
        yield "customer", (i, "A", "Oak", 1, "07", 5, "BUILDING", "First")
        if i == 121:
            continue
        day = "1993-11-01"
        yield "orders", (i, i, "O", 200, day, "2-HIGH", "a", 0, "booked")
        for j in (1, 2):
            yield "lineitem", (
                i, j, 1, j, 155, 100, 0, 0, "R", "O", "1995-09-15", "1995-09-16",
                "1995-09-17", "PICK UP", "MAIL",
            )  # fmt: skip
    for i, mode in enumerate(("MAIL", "SHIP", "AIR", "AIR REG"), 130):
        priority = "1-URGENT" if i % 2 else "4-LOW"
        yield "orders", (
            i, 1, "O", 100, "1993-07-01", priority, "a", 0, "special requests",
        )  # fmt: skip
        yield "lineitem", (
            i, 1 + i % 2, 1, 1, 10, 100, 0.06, 0, "N", "F", "1994-04-01",
            "1994-04-02", "1994-04-03", "DELIVER IN PERSON", mode,
        )  # fmt: skip


def report_database(database, dialect: str, tables: list[str]) -> None:
    for statement in tpch_schema(dialect, tables).strip(";\n").split(";"):
        database.execute(statement)
    if dialect == "duckdb":
        # The generated SQL reads the Arrow layout. Mirror the contract's ordinals
        # in temporary views over the very tables that the original SQL reads.
        start = 0
        for index, table in enumerate(tables):
            fields = TABLES[table].split()
            names = ", ".join(
                f"{field.partition(':')[0]} AS c{start + n}"
                for n, field in enumerate(fields)
            )
            database.execute(
                f"CREATE TEMP VIEW pietto_arrow_{index} AS SELECT {names} FROM {table}"
            )
            start += len(fields)


@pytest.mark.parametrize("dialect", BARE)
@pytest.mark.parametrize("report", [*TPCH, *TIED, "sorted_groups"])
def test_original_and_converted_report_rows(tmp_path: Path, dialect: str, report: str):
    """Execute both texts over synthetic rows, including duplicates, NULL and ties."""
    sql = {**TPCH, **TIED, "sorted_groups": SORTED_GROUPS}[report]
    tie = TIE_KEYS.get(report)
    if tie is not None:
        key = tie[0]
        sql = sql.replace("\nlimit", f", {key} ASC\nlimit")
    run = convert_tpch(tmp_path, dialect, spelled(dialect, sql))
    assert run.code == 0, run.text
    original = (tmp_path / "report.sql").read_text("utf-8")
    converted = (tmp_path / "converted/generated.sql").read_text("utf-8")
    tables = [table for table in TABLES if f"@{table}" in sql]
    if dialect == "duckdb":
        duckdb = pytest.importorskip("duckdb", reason="it runs both queries")
        connection = duckdb.connect(config={"threads": 1})
    else:
        connection = sqlite3.connect(":memory:")
    with contextlib.closing(connection) as db:
        report_database(db, dialect, tables)
        empty = [(None,)] if report in ("q06", "q14", "q19") else []
        for text in (original, converted):
            assert db.execute(text).fetchall() == empty
        for table in tables:
            rows = [row for name, row in report_rows() if name == table]
            placeholders = ", ".join("?" for _ in rows[0])
            db.executemany(f"INSERT INTO {table} VALUES ({placeholders})", rows)
        expected = db.execute(original).fetchall()
        actual = db.execute(converted).fetchall()
        assert expected
        if tie is not None:
            _, index, limit = tie
            assert [row[index] for row in expected] == list(range(1, limit + 1))
        if report == "sorted_groups":
            assert expected == [(2,)] * 120 + [(1,)] * 4
        for left, right in zip(expected, actual, strict=True):
            for a, b in zip(left, right, strict=True):
                # SQLite returns Pietto Decimal as text. DuckDB returns the original
                # AVG as a double. The chosen values have short decimal expansions.
                if isinstance(a, float):
                    assert Decimal(str(a)) == Decimal(str(b))
                else:
                    assert a == b
        if report == "q01":
            # The price sum is now 24716. Its mean over 240 lines is recurring.
            db.execute(
                "UPDATE lineitem SET l_extendedprice = 100 + l_orderkey % 7 "
                "WHERE l_returnflag = 'R'"
            )
            means = []
            for text in (original, converted):
                [price] = [
                    row[7] for row in db.execute(text).fetchall() if row[0] == "R"
                ]
                means.append(Decimal(str(price)))
            source_mean, target_mean = means
            assert source_mean != target_mean
            assert target_mean == Decimal("102.983333333333")
            assert source_mean.quantize(Decimal("1e-12")) == target_mean
            assert ("quotient_places", dialect) in premises(tmp_path)


def test_a_total_over_a_join_names_both_ways_to_its_key(tmp_path: Path):
    """The contract holds no key: one comes from the database's own schema, or from the user."""
    first, second = tmp_path / "dump", tmp_path / "hand"
    first.mkdir()
    second.mkdir()
    run = convert_tpch(first, "postgres", TPCH["q14"], keys=False)
    assert run.code == 1, run.text
    [found] = run.json["diagnostics"]
    assert found["code"] == "PIE-S2333"
    assert (
        "knows no unique key over l_partkey of lineitem and p_partkey of part: name a "
        "catalog snapshot or a schema dump of the database with --from"
    ) in found["suggestion"]
    assert "--draft" in found["suggestion"]
    assert not (first / "converted").exists()
    run = convert_tpch(first, "postgres", TPCH["q14"])
    assert run.code == 0, run.text
    review = json.loads((first / "converted" / "review.json").read_text("utf-8"))
    part = review["source"]["tables"][-1]
    assert part["project_source"] == "part"
    assert part["unique"] == [
        {"fields": ["p_partkey"], "verification": "enforced_by_the_database"}
    ]

    run = convert_tpch(second, "postgres", TPCH["q14"], "--draft", keys=False)
    assert run.code == 1 and run.json["draft"] == "converted"
    draft = second / "converted"
    review = json.loads((draft / "review.json").read_text("utf-8"))
    assert (review["status"], review["check"]) == ("draft", "refused")
    assert {
        "source": "part",
        "fields": ["p_partkey"],
        "verification": "not_checked",
    } in (review["keys"])
    assert review["diagnostics"] == run.json["diagnostics"]
    assert not (draft / "generated.sql").exists()
    assert cli.run("check", "--project", draft).code == 1
    module = (draft / "main.pietto").read_text("utf-8")
    place = f"{found['line']}:{found['column']} {found['construct']} PIE-S2333"
    assert f"# pietto import: unconverted {place}\n" in module
    key = "imported_key = unique(p_partkey)\n"
    assert f"    # {key}" in module
    (draft / "main.pietto").write_text(module.replace(f"# {key}", key), "utf-8")
    emitted = cli.run(
        *("emit-sql", "--project", draft, "--module", "main.pietto"),
        *("--kind", "query", "--name", "report", "--dialect", "postgres"),
        *("--emission-contract", "contract.json", "--format", "json"),
    ).json
    assert emitted["status"] == "VERIFIED"
    assert emitted["sql"].encode() == (first / "converted/generated.sql").read_bytes()


def test_a_limit_over_a_primary_key_names_both_ways_to_it(tmp_path: Path):
    sql = "select o_orderkey, o_clerk from @orders order by o_orderkey limit 3"
    first, second = tmp_path / "dump", tmp_path / "hand"
    first.mkdir()
    second.mkdir()
    run = convert_tpch(first, "postgres", sql, "--draft", keys=False)
    [found] = run.json["diagnostics"]
    assert found["code"] == "PIE-S2389"
    hint = "knows no unique key over o_orderkey of orders: name a catalog snapshot"
    assert hint in found["suggestion"] and "--draft" in found["suggestion"]
    draft = first / "converted" / "main.pietto"
    key = "imported_key = unique(o_orderkey)\n"
    module = draft.read_text("utf-8")
    assert f"    # {key}" in module
    draft.write_text(module.replace(f"# {key}", key), "utf-8")
    assert cli.run("check", "--project", first / "converted").code == 0
    run = convert_tpch(second, "postgres", sql)
    assert run.code == 0, run.text
    # The key of a table serves the queries over its subqueries too.
    third = tmp_path / "block"
    third.mkdir()
    block = f"with q as ({sql.partition(' order')[0]}) {sql.replace('@orders', 'q')}"
    run = convert_tpch(third, "postgres", block, keys=False)
    [found] = run.json["diagnostics"]
    assert hint in found["suggestion"]
    run = convert_tpch(third, "postgres", block)
    assert run.code == 0, run.text


def test_a_proposed_key_has_no_field_that_can_be_none(tmp_path: Path) -> None:
    """The rows without a day tie in a key with the day."""
    space = Space(tmp_path, "sqlite")
    fields = space.contract["sources"][0]["fields"]
    fields.append(json.loads(json.dumps(fields[1])))
    fields[2].update(ordinal=2, name="noted_at", column="noted_at")
    fields[1]["representation"]["nullable"] = True
    sql = "SELECT noted_at FROM events ORDER BY occurred_at, id LIMIT 3"
    run = space.run(sql, "--draft", "--format", "json")
    [found] = run.json["diagnostics"]
    assert found["code"] == "PIE-S2389"
    assert "knows no unique key over id of events:" in found["suggestion"]
    module = space.output / "main.pietto"
    text = module.read_text("utf-8")
    key = "imported_key = unique(id)\n"
    assert f"    # {key}" in text
    module.write_text(text.replace(f"# {key}", key), "utf-8")
    assert cli.run("check", "--project", space.output).code == 0


def test_a_key_that_the_schema_does_not_have_is_named_so(tmp_path: Path):
    """With --from the hint names neither --from again nor a comment that no draft has."""
    for sql, key in (
        (
            "select sum(o_totalprice) as n from @orders join @lineitem "
            "on o_orderkey = l_orderkey",
            "l_orderkey of lineitem",
        ),
        (
            "select o_orderkey, o_custkey from @orders order by o_custkey limit 3",
            "o_custkey of orders",
        ),
    ):
        root = tmp_path / key.split()[0]
        root.mkdir()
        run = convert_tpch(root, "postgres", sql, "--draft")
        assert run.code == 1, run.text
        [found] = run.json["diagnostics"]
        assert (
            f"; the --from files state no unique key over {key}" in found["suggestion"]
        ), found
        assert "--draft" not in found["suggestion"]
        review = json.loads((root / "converted" / "review.json").read_text("utf-8"))
        assert review["keys"] == []
        module = (root / "converted" / "main.pietto").read_text("utf-8")
        assert "take the #" not in module
    # A file without the table leaves both ways.
    (tmp_path / "other.sql").write_text(
        "CREATE TABLE public.other (id bigint PRIMARY KEY);\n", "utf-8"
    )
    run = convert_tpch(
        *(tmp_path, "postgres"),
        "select o_orderkey, o_clerk from @orders order by 1 limit 3",
        *("--from", "other.sql"),
        keys=False,
    )
    [found] = run.json["diagnostics"]
    assert "name a --from file that has the table" in found["suggestion"]


def test_a_key_comes_from_a_schema_and_not_from_a_test(tmp_path: Path):
    """A dbt test is a promise, and the review says who keeps a key of DuckDB."""
    report = "select o_custkey from @orders"
    manifest = {
        "metadata": {
            "dbt_schema_version": "https://schemas.getdbt.com/dbt/manifest/v12.json"
        }
    }
    (tmp_path / "manifest.json").write_text(json.dumps(manifest), "utf-8")
    run = convert_tpch(
        tmp_path, "postgres", report, "--from", "manifest.json", keys=False
    )
    assert run.code == 2
    [error] = run.json["errors"]
    assert error["kind"] == "draft_input_not_admitted"
    assert "dbt" in error["message"] and error["path"] == "manifest.json"
    # No database holds the registered data of DuckDB.
    arrow = tmp_path / "arrow"
    arrow.mkdir()
    assert convert_tpch(arrow, "duckdb", report).code == 0
    review = json.loads((arrow / "converted" / "review.json").read_text("utf-8"))
    [table] = review["source"]["tables"]
    assert table["unique"] == [
        {"fields": ["o_orderkey"], "verification": "checked_by_execute"}
    ]
    # A dump can leave out the tables that inherit from one, whose rows a key does not cover.
    assert convert_tpch(tmp_path, "postgres", report).code == 0
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    [note] = review["source"]["key_notes"]
    assert "pg_dump -t" in note


def test_a_statement_too_deep_for_the_compiler_is_no_fault_of_the_contract(
    tmp_path: Path,
):
    tests = " and ".join(f"o_custkey <> {n}" for n in range(360))
    run = convert_tpch(
        tmp_path, "postgres", f"select o_custkey from @orders where {tests}", "--draft"
    )
    assert (run.code, run.json["errors"]) == (1, []), run.text
    [found] = run.json["diagnostics"]
    assert (found["code"], found["construct"]) == ("PIE-S2006", "query")
    assert run.json["draft"] == "converted"
    module = (tmp_path / "converted" / "main.pietto").read_text("utf-8")
    assert "# pietto import: unconverted 1:1 query PIE-S2006\n" in module


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb"])
def test_a_sum_and_its_count_are_refused_once(tmp_path: Path, dialect: str) -> None:
    """The module counts the values of a sum that can be NULL, and the SQL has no such count."""
    sql = "select sum(round(o_totalprice, 1)) as s from @orders"
    run = convert_tpch(tmp_path, dialect, sql, "--draft")
    [found] = run.json["diagnostics"]
    assert (found["code"], found["construct"]) == ("PIE-S2315", "function call")
    assert "Aggregate function sum takes" in found["message"]
    module = (tmp_path / "converted" / "main.pietto").read_text("utf-8")
    assert module.count("# pietto import: unconverted 1:8 function call PIE-S2315") == 1
    two = sql.replace(" from", ", sum(round(o_totalprice, 0)) as t from")
    found = convert_tpch(tmp_path, dialect, two).json["diagnostics"]
    assert [(d["code"], d["column"]) for d in found] == [
        ("PIE-S2315", 8),
        ("PIE-S2315", two.index("sum(round(o_totalprice, 0") + 1),
    ]


def test_a_refused_total_is_refused_without_its_round(tmp_path: Path) -> None:
    """The module rounds the total of a quotient to MySQL's places, and the SQL has no `round`."""
    sql = "select sum(o_totalprice / 2) as s from @orders"
    [found] = convert_tpch(tmp_path, "mysql", sql).json["diagnostics"]
    assert (found["code"], found["construct"]) == ("PIE-S2315", "function call")
    own = "select round(sum(o_totalprice / 2), 2) as s, abs(sum(o_custkey)) as t from @orders"
    [found] = convert_tpch(tmp_path, "mysql", own).json["diagnostics"]
    place = ("PIE-S2315", own.index("sum(o_total") + 1)
    assert (found["code"], found["column"]) == place


def test_equal_refusals_are_printed_once(tmp_path: Path):
    one = "select o_custkey as k, o_clerk as c from @orders"
    run = convert_tpch(tmp_path, "postgres", " union all ".join([one] * 40))
    found = run.json["diagnostics"]
    assert run.code == 1 and found, run.text
    assert all(d not in found[:i] for i, d in enumerate(found)), found[:3]


@pytest.mark.parametrize(
    ("dialect", "sql", "premise"),
    [
        (
            "postgres",
            "select o_totalprice / 3 as v from @orders",
            {"quotient_places": "postgres"},
        ),
        (
            "mysql",
            "select o_totalprice / o_custkey as v from @orders",
            {
                "quotient_places": "div_precision_increment is 4",
                "zero_divisor": "MySQL gives NULL, Pietto's SQL fails",
            },
        ),
        (
            "mysql",
            "select avg(o_totalprice) as v from @orders",
            {"quotient_places": "div_precision_increment is 4"},
        ),
        (
            "mysql",
            "select v * 2 as w from (select o_totalprice / 7 as v from @orders) q",
            {
                "quotient_places": "div_precision_increment is 4",
                "zero_divisor": "MySQL gives NULL, Pietto's SQL fails",
            },
        ),
        (
            "postgres",
            "select sum(o_custkey) as v from @orders",
            {"total_range": "signed 64 bits"},
        ),
        (
            "postgres",
            "select sum(o_custkey) * 2 as v from @orders",
            {"total_range": "signed 64 bits", "number_range": "signed 64 bits"},
        ),
        (
            "postgres",
            "select o_totalprice * o_totalprice * o_totalprice as v from @orders",
            {"number_range": "at most 38 digits"},
        ),
        (
            "postgres",
            "select count(*) from @orders",
            {"output_label": "count"},
        ),
        (
            "mysql",
            "select distinct case when o_custkey > 1 then 'Low' else 'low' end as v "
            "from @orders",
            {"text_collation": "the connection's collation"},
        ),
        # A view would hide the column of the key behind the output.
        (
            "mysql",
            "select rank() over (order by o_custkey) as r, o_orderkey as o_custkey "
            "from @orders",
            {"base_table": "tpch.orders"},
        ),
        (
            "mysql",
            "select o_orderkey as o_custkey, count(*) as n from @orders "
            "group by o_custkey, o_orderkey",
            {"base_table": "tpch.orders"},
        ),
        (
            "mysql",
            "select o_custkey from @orders o where exists (select o.o_orderkey as "
            "o_custkey from @customer where c_custkey = o.o_custkey)",
            {"base_table": "tpch.orders"},
        ),
        # Over a view that computes the key, HAVING would compare the constant.
        (
            "mysql",
            "select 'o_custkey', count(*) as n from @orders group by o_custkey "
            "having o_custkey > 1",
            {"base_table": "tpch.orders", "output_label": "column_1"},
        ),
        # The connection's collation can hold the two keys equal.
        (
            "mysql",
            "select coalesce(o_clerk, 'N/A') as u, coalesce(o_clerk, 'n/a') as l, "
            "count(*) as n from @orders group by 1, 2",
            {"text_collation": "the connection's collation"},
        ),
        (
            "mysql",
            "select coalesce(o_clerk, 'N/A') as u, coalesce(o_clerk, 'n/a') as l "
            "from @orders",
            {},
        ),
    ],
)
def test_a_review_names_what_the_equality_rests_on(
    tmp_path: Path, dialect: str, sql: str, premise: dict[str, str]
):
    written(tmp_path, dialect, sql)
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    found = {
        p["key"]: p["about"] for c in review["certificates"] for p in c["premises"]
    }
    assert found == premise


@pytest.mark.parametrize(
    ("sql", "lines"),
    [
        (
            "select v, count(*) as n, max(v) as m from @block group by v order by v",
            ["let v_key = round(v, 6)", "v = v_key", "m = round(max(v), 6)"],
        ),
        (
            "select o_orderkey, v, rank() over (partition by v order by v * 2) as r "
            "from @block order by v desc, o_orderkey",
            [
                "v = round(v, 6)",
                "r = rank() window(partition by round(v, 6) order by round(v * 2, 6))",
                "order by round(q.v, 6) desc, o_orderkey",
            ],
        ),
        (
            "select o_orderkey, v * 2 as w from (select o_orderkey, v, rank() over "
            "(order by o_orderkey) as r from @block) z where r < 9",
            ["v = round(v, 6)", "w = v * 2"],
        ),
        (
            "select o_orderkey, v * 2 as w from (select o_orderkey, v, case when "
            "o_orderkey in (select o_custkey from @orders) then 1 else 0 end as m "
            "from @block) z",
            ["v = round(v, 6)", "w = v * 2"],
        ),
        (
            "select o_orderkey, (select avg(v) from @block) * rank() over "
            "(order by o_orderkey) as r from @orders",
            ["r = round(scalar one_row.avg * rank() window(order by o_orderkey), 10)"],
        ),
    ],
)
def test_mysql_groups_sorts_and_stores_a_quotient_by_its_places(
    tmp_path: Path, sql: str, lines: list[str]
):
    block = "(select o_orderkey, o_totalprice / o_custkey as v from @orders) q"
    query = written(tmp_path, "mysql", sql.replace("@block", block))
    found = [line.strip() for line in query.splitlines()]
    assert [line for line in lines if line not in found] == [], query


def test_every_refused_part_has_a_diagnostic_and_a_gap_in_the_draft(tmp_path: Path):
    sql = """select o_custkey, md5(o_clerk) as h, count(*) as n
from @orders
where o_orderdate ~ 'x' and o_custkey > 3
group by o_custkey
order by n limit 3 offset 1"""
    run = convert_tpch(tmp_path, "postgres", sql, "--draft")
    assert run.code == 1, run.text
    found = [(d["line"], d["column"], d["construct"]) for d in run.json["diagnostics"]]
    assert found == [
        (1, 19, "function call"),
        (3, 7, "operator"),
        (5, 18, "LIMIT"),
    ]
    module = (tmp_path / "converted" / "main.pietto").read_text("utf-8")
    assert (
        module.split("query report:\n", 1)[1]
        == """\
    from orders
    where:
        # pietto import: unconverted 3:7 operator
        ...
        o_custkey > 3
    group by o_custkey
    select:
        o_custkey
        # pietto import: unconverted 1:19 function call
        h = ...
        n = count()
    order by n
    # pietto import: unconverted 5:18 LIMIT
    limit ...
"""
    )
    checked = cli.run("check", "--project", tmp_path / "converted", "--format", "json")
    assert checked.code == 1 and "PIE-P1000" in checked.text
    text = convert_tpch(tmp_path, "postgres", sql, "--draft", "--format", "text")
    assert text.code == 2 and b"output_path" in text.err


def test_a_draft_is_written_only_for_a_refusal(tmp_path: Path):
    run = convert_tpch(tmp_path, "postgres", "select o_custkey from @orders", "--draft")
    assert (run.code, run.json["ok"]) == (0, True)
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    assert (review["status"], review["emission"]) == ("candidate", "VERIFIED")
    broken = tmp_path / "broken"
    broken.mkdir()
    run = convert_tpch(
        broken, "postgres", "select o_custkey from @orders where", "--draft"
    )
    assert (run.code, run.json["draft"]) == (1, None)
    assert not (broken / "converted").exists()
    # The compiler takes this query, and only the target does not: the draft checks no more.
    refused = tmp_path / "refused"
    refused.mkdir()
    frame = "ORDER BY id ROWS BETWEEN 1 PRECEDING AND CURRENT ROW"
    run = Space(refused, "sqlite").run(
        f"SELECT id, avg(id) OVER ({frame}) AS a FROM main.events",
        *("--format", "json", "--draft"),
    )
    assert [d["code"] for d in run.json["diagnostics"]] == ["PIE-B1003"]
    module = refused / "converted" / "main.pietto"
    text = module.read_text("utf-8")
    assert text.endswith("    ...\n")
    assert cli.run("check", "--project", refused / "converted").code == 1
    module.write_text(text.removesuffix("    ...\n"), "utf-8")
    assert cli.run("check", "--project", refused / "converted").code == 0


def written(tmp_path: Path, dialect: str, sql: str, **options) -> str:
    """The query's lines of the converted module."""
    run = convert_tpch(tmp_path, dialect, sql, **options)
    assert run.code == 0, run.text
    text = (tmp_path / "converted" / "main.pietto").read_text(encoding="utf-8")
    return text.split("query report:\n", 1)[1]


@pytest.mark.parametrize(
    ("dialect", "sql", "line"),
    [
        # M03: the equality that every branch repeats joins; the OR keeps the rest.
        (
            "postgres",
            "select p_size from @lineitem, @part where "
            "(p_partkey = l_partkey and p_size = 1) or (p_partkey = l_partkey and p_size = 2)",
            "    inner join part on part.p_partkey == lineitem.l_partkey\n"
            "    where (part.p_size == 1 or part.p_size == 2)\n",
        ),
        (
            "postgres",
            "select p_size from @lineitem, @part where p_size = 1 or l_partkey = p_partkey",
            "    cross join part\n",
        ),
        ("postgres", "select -p_size as n from @part", "        n = -p_size\n"),
        (
            "mysql",
            "select p_size * (p_size - 1) as n from @part",
            "        n = p_size * (p_size - 1)\n",
        ),
        # M08
        (
            "postgres",
            "select case p_size when 1 then 'a' when 2 then 'b' end as n from @part",
            '        n = "a" if p_size == 1 else "b" if p_size == 2 else None\n',
        ),
        # M09: the default escape character of the dialect, and Pietto's own.
        (
            "postgres",
            "select p_size from @part where p_name like 'a!b\\%c%'",
            '    where p_name like "a!!b!%c%"\n',
        ),
        (
            "mysql",
            "select p_size from @part where p_name not like 'a|_b%' escape '|'",
            '    where p_name not like "a!_b%"\n',
        ),
        # M11
        (
            "postgres",
            "select p_size from @part where p_size not between 1 and 5",
            "    where not (1 <= p_size <= 5)\n",
        ),
        # M13: the last day of a shorter month, as the engines give it.
        (
            "postgres",
            "select o_custkey from @orders "
            "where o_orderdate < date '1996-01-31' + interval '1 month'",
            '    where o_orderdate < "1996-02-29"\n',
        ),
        (
            "mysql",
            "select o_custkey from @orders "
            "where o_orderdate < date '1996-02-29' + interval 1 year",
            '    where o_orderdate < "1997-02-28"\n',
        ),
        (
            "postgres",
            "select o_custkey from @orders where o_orderdate = '1996-02-29'",
            '    where o_orderdate == "1996-02-29"\n',
        ),
        # M05, M14: an expression that groups gets a name first.
        (
            "postgres",
            "select extract(year from o_orderdate) as y, count(*) as n "
            "from @orders group by extract(year from o_orderdate) order by y",
            "    let y = year(o_orderdate)\n    group by y\n    select:\n        y\n",
        ),
        (
            "mysql",
            "select year(o_orderdate) as y, count(*) as n from @orders group by 1",
            "    let y = year(o_orderdate)\n    group by y\n",
        ),
        (
            "mysql",
            "select substring(p_name, 1, 2) as s from @part",
            "substr(p_name, 1, 2)\n",
        ),
        # M16
        (
            "postgres",
            "select c_custkey from @customer c "
            "where not exists (select 1 from @orders o where o.o_custkey = c.c_custkey)",
            "    where not any(o.o_custkey == customer.c_custkey for o in orders)\n",
        ),
        # M17, M18
        (
            "postgres",
            "with big as (select o_custkey from @orders where o_totalprice > 9) "
            "select c_custkey from @customer where c_custkey not in (select o_custkey from big)",
            "    where c_custkey not in listed\n",
        ),
        # M20, M21: None where the dialect puts it.
        ("postgres", "select distinct p_size from @part", "    select distinct:\n"),
        (
            "mysql",
            "select nullif(p_size, 1) as n from @part order by n",
            "    order by n nulls first\n",
        ),
        (
            "postgres",
            "select nullif(p_size, 1) as n from @part order by n",
            "    order by n\n",
        ),
        (
            "postgres",
            "select nullif(p_size, 1) as n from @part order by 1 desc",
            "    order by n desc nulls first\n",
        ),
        (
            "postgres",
            "select o_custkey, sum(o_totalprice) as t from @orders group by o_custkey "
            "order by t desc",
            "    order by t desc\n",
        ),
        # M23, M24
        (
            "postgres",
            "select o_orderkey, rank() over (partition by o_custkey order by o_orderdate) as r "
            "from @orders",
            "        r = rank() window(partition by o_custkey order by o_orderdate)\n",
        ),
        (
            "postgres",
            "select o_custkey as k from @orders union select c_custkey from @customer",
            "    union distinct operand, operand_2\n",
        ),
        (
            "sqlite",
            "select o_orderdate as d from @orders except select l_shipdate from @lineitem",
            "    except distinct operand, operand_2\n",
        ),
        # M06 on MySQL: the places that MySQL's own division gives, rounded once.
        (
            "mysql",
            "select avg(o_totalprice) as a, sum(o_totalprice) / count(*) as b from @orders",
            "        a = round(avg(o_totalprice), 6)\n"
            "        b = round((sum(o_totalprice) if count(o_totalprice) > 0 else None) / count(), 6)\n",
        ),
        (
            "postgres",
            "select avg(o_totalprice) as a from @orders",
            "        a = avg(o_totalprice)\n",
        ),
        # Groups that show every key and no total are the distinct rows.
        (
            "postgres",
            "select o_custkey as k, extract(year from o_orderdate) as y "
            "from @orders group by o_custkey, 2 order by k",
            "    let y = year(o_orderdate)\n    select distinct:\n"
            "        k = o_custkey\n        y\n    order by k\n",
        ),
        (
            "mysql",
            "select o_custkey from @orders group by o_custkey, o_clerk having count(*) > 1",
            "    group by o_custkey, o_clerk\n    select:\n        o_custkey\n"
            "    having count() > 1\n",
        ),
        (
            "postgres",
            "select cast(o_custkey as bigint) as k, count(*) as n from @orders group by 1",
            "    let k = o_custkey\n    group by k\n    select:\n        k\n",
        ),
        # M14: each part of a day has its own function.
        (
            "postgres",
            "select extract(year from o_orderdate) as y, extract(month from o_orderdate) as m, "
            "extract(day from o_orderdate) as d from @orders",
            "        y = year(o_orderdate)\n        m = month(o_orderdate)\n        d = day(o_orderdate)\n",
        ),
        # A label that is also a field of an input: the order reads the output's own value.
        (
            "postgres",
            "select c_name as c_phone, c_custkey from @customer order by c_phone, c_custkey",
            "    order by customer.c_name, c_custkey\n",
        ),
        (
            "mysql",
            "select a.o_orderkey as o_orderkey, a.o_custkey + 1 as n from @orders a "
            "join @orders b on a.o_orderkey = b.o_custkey order by 1 desc, n",
            "    order by a.o_orderkey desc, n\n",
        ),
        # An output over totals is any expression.
        (
            "mysql",
            "select o_custkey, case when sum(o_totalprice) > 9 then 'a' else 'b' end as c "
            "from @orders group by o_custkey",
            '        c = "a" if sum(o_totalprice) > 9 else "b"\n',
        ),
        (
            "mysql",
            "select round(sum(o_totalprice) / count(*), 2) as r from @orders",
            "        r = round((sum(o_totalprice) if count(o_totalprice) > 0 else None) / count(), 2)\n",
        ),
        # `*` lists the tables as the FROM does, also where a comma list joins them otherwise.
        (
            "postgres",
            "with a as (select o_orderkey as k from @orders), b as (select p_size as s, "
            "p_partkey as p from @part), c as (select l_partkey as l, l_orderkey as o from "
            "@lineitem) select * from a, b, c where k = o and l = p",
            "    from a\n    inner join c on a.k == c.o\n    inner join b on c.l == b.p\n"
            "    select:\n        k = a.k\n        s = b.s\n        p = b.p\n"
            "        l = c.l\n        o = c.o\n",
        ),
        (
            "mysql",
            "select t.*, upper(trim(o_clerk)) as c from (select o_clerk from @orders) t",
            "        o_clerk\n        c = upper(trim(o_clerk))\n",
        ),
        # M27
        (
            "postgres",
            "select cast(o_totalprice as numeric(20, 4)) as p, o_custkey::numeric(20,0) as k, "
            "cast(o_clerk as text) as c, cast(o_orderdate as date) as d from @orders "
            "where o_orderdate >= cast('1996-01-01' as date)",
            '    where o_orderdate >= "1996-01-01"\n    select:\n'
            "        p = Decimal(o_totalprice, 20, 4)\n        k = Decimal(o_custkey, 20, 0)\n"
            "        c = o_clerk\n        d = o_orderdate\n",
        ),
        # MySQL reads two backslashes as one.
        (
            "mysql",
            "select o_custkey from @orders where o_clerk = 'a\\\\b'",
            '    where o_clerk == "a\\\\b"\n',
        ),
    ],
)
def test_each_rule_writes_its_form(tmp_path: Path, dialect: str, sql: str, line: str):
    assert line in written(tmp_path, dialect, sql)


@pytest.mark.parametrize(
    ("dialect", "sql", "detail", "construct"),
    [
        (
            "mysql",
            "select p_size / 2 as h from @part",
            "sql_construct_not_admitted",
            "operator",
        ),
        ("postgres", "select p_size from @part where p_name ilike 'a'", None, "LIKE"),
        ("postgres", "select p_size from @part limit 5 offset 2", None, "LIMIT"),
        # The contract may leave a column of a table out.
        ("postgres", "select * from @part", None, "SELECT *"),
        # A cast that rounds, or that MySQL ends with the nearest number.
        (
            "postgres",
            "select cast(o_totalprice as numeric(12, 1)) as p from @orders",
            None,
            "CAST",
        ),
        (
            "mysql",
            "select cast(o_totalprice as decimal(20, 4)) as p from @orders",
            None,
            "CAST",
        ),
        (
            "postgres",
            "select trim(leading from o_clerk) as c from @orders",
            None,
            "TRIM",
        ),
        (
            "postgres",
            "select c_custkey from @customer, @orders where c_custkey = custkey",
            "sql_column_missing",
            "column",
        ),
        (
            "postgres",
            "select o_custkey from @orders a join @orders b on a.o_orderkey = b.o_orderkey",
            "sql_column_conflict",
            "column",
        ),
        (
            "postgres",
            "select c_custkey from @customer where c_custkey in "
            "(select o_custkey from @orders where o_totalprice > c_acctbal)",
            "sql_construct_not_admitted",
            "correlated subquery",
        ),
        (
            "postgres",
            "select o_custkey from @orders where o_orderdate = '1996-2-29'",
            "sql_literal_out_of_range",
            "operator",
        ),
        (
            "postgres",
            "select o_custkey, count(*) as n from @orders group by o_clerk",
            "sql_construct_not_admitted",
            "column that is not grouped",
        ),
        (
            "postgres",
            "select o_custkey as o_clerk, count(*) as n from @orders "
            "group by o_custkey, o_clerk having o_clerk > 'a'",
            "sql_construct_not_admitted",
            "column",
        ),
        # MySQL ranks by the output `k` here.
        (
            "mysql",
            "select n, rank() over (order by k) as r, n as k from "
            "(select p_partkey as n, p_size as k from @part) p",
            "sql_construct_not_admitted",
            "column",
        ),
        (
            "postgres",
            "select o_custkey from @orders where exists (select 1 from "
            "(select c_custkey as c from @customer) y where y.c = o_custkey limit 1)",
            "sql_construct_not_admitted",
            "EXISTS with WITH or LIMIT",
        ),
        (
            "mysql",
            "select n from (select p_partkey as n, p_size as k from @part) p "
            "where exists (select p.k as n from @customer where c_custkey = p.n)",
            "sql_construct_not_admitted",
            "EXISTS that labels a column of the query around it",
        ),
        (
            "sqlite",
            "select o_custkey from @orders where exists (select 1 from @customer "
            "where c_custkey = o_custkey and c_nationkey > "
            "(select min(c_nationkey) from @customer))",
            "sql_construct_not_admitted",
            "scalar subquery in an EXISTS",
        ),
        # MySQL makes a text of it, and rounds the text of a time where it reads its year.
        (
            "mysql",
            "select nullif(l_shipdate, l_commitdate) as d from @lineitem",
            "sql_construct_not_admitted",
            "function call",
        ),
        (
            "mysql",
            "select p_size from @part where p_size > 1 and p_name regexp '^a'",
            "sql_construct_not_admitted",
            "REGEXP",
        ),
        # To MySQL these are one key.
        (
            "mysql",
            "select case when p_size = 1 then p_partkey > 1 else p_size > 2 end as a, "
            "case p_size > 2 when p_size = 1 then p_partkey > 1 end as b, "
            "count(*) as n from @part group by 1, 2",
            "sql_construct_not_admitted",
            "GROUP BY item",
        ),
    ],
)
def test_a_form_whose_value_differs_is_refused(
    tmp_path: Path, dialect: str, sql: str, detail: str | None, construct: str
):
    run = convert_tpch(tmp_path, dialect, sql)
    assert run.code == 1, run.text
    [found] = run.json["diagnostics"]
    assert found["construct"] == construct, found
    assert found["detail"] == (detail or "sql_construct_not_admitted"), found


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb", "sqlite"])
def test_an_exists_over_a_query_reads_a_table_of_the_module(
    tmp_path: Path, dialect: str
):
    query = written(
        tmp_path,
        dialect,
        "with big as (select l_orderkey as k, max(l_quantity) as q from @lineitem "
        "group by l_orderkey) select o_custkey from @orders where exists "
        "(select 1 from big where k = o_orderkey and q > 3) and not exists (select 1 "
        "from (select c_custkey as c from @customer) y where y.c = o_custkey) "
        "and o_custkey in (select c_custkey from @customer)",
    )
    assert query.startswith("    from orders\n    where:\n        any(big_row.k == ")
    assert " for y_row in y)\n        o_custkey in listed\n" in query
    text = (tmp_path / "converted" / "main.pietto").read_text("utf-8")
    blocks = [line for line in text.splitlines() if line.startswith("table ")]
    assert blocks == ["table big:", "table y:", "table listed:"]


def test_a_review_names_the_collation_that_a_comparison_rests_on(tmp_path: Path):
    written(tmp_path, "mysql", TPCH["q12"], collation="utf8mb4_0900_ai_ci")
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    premises = {
        (p["key"], p["about"]) for c in review["certificates"] for p in c["premises"]
    }
    assert ("text_collation", "lineitem.l_shipmode utf8mb4_0900_ai_ci") in premises


@pytest.mark.parametrize("report", TPCH)
def test_a_file_that_stores_real_numbers_converts_the_same_reports(
    tmp_path: Path, report: str
):
    run = convert_tpch(
        tmp_path, "sqlite", spelled("sqlite", TPCH[report]), money="sqlite_real"
    )
    assert run.code == 0, run.text


def premises(tmp_path: Path) -> set[tuple[str, str]]:
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    return {
        (p["key"], p["about"]) for c in review["certificates"] for p in c["premises"]
    }


ZERO_DUCKDB = (
    "zero_divisor",
    "DuckDB gives an infinity or NaN for / and fails for //, Pietto's SQL fails",
)
ZERO_SQLITE = ("zero_divisor", "SQLite gives NULL, Pietto's SQL fails")
BINARY64 = (
    "binary64_arithmetic",
    "SQLite rounds to binary64, Pietto's SQL is exact or fails",
)


@pytest.mark.parametrize(
    ("dialect", "sql", "line", "premise"),
    [
        # M07: DuckDB divides every two numbers in binary64, SQLite divides Ints as Pietto does.
        (
            "duckdb",
            "select p_size / 2 as h from @part",
            "        h = Float(p_size) / 2\n",
            ZERO_DUCKDB,
        ),
        (
            "duckdb",
            "select 100.00 * sum(o_totalprice) / count(*) as r from @orders",
            "        r = Float(100.00 * (sum(o_totalprice) if count(o_totalprice) > 0 else None)) / Float(count())\n",
            ZERO_DUCKDB,
        ),
        (
            "duckdb",
            "select 1 / 3 as x, p_size // 2 as h from @part",
            "        x = Float(1) / 3\n        h = p_size / 2\n",
            ZERO_DUCKDB,
        ),
        (
            "sqlite",
            "select l_extendedprice / l_quantity as h from @lineitem",
            "        h = l_extendedprice / l_quantity\n",
            ("quotient_places", "sqlite"),
        ),
        (
            "duckdb",
            "select round(sum(l_extendedprice * l_tax), 2) as r from @lineitem",
            "        r = round(sum(l_extendedprice * l_tax) if count(l_extendedprice * l_tax) > 0 else None, 2)\n",
            None,
        ),
        (
            "duckdb",
            "select cast(l_tax as decimal(18, 4)) as t from @lineitem",
            "        t = Decimal(l_tax, 18, 4)\n",
            None,
        ),
        # A Float beside another number, which every engine converts by itself.
        (
            "duckdb",
            "select case when p_size > 1 then o_totalprice * (p_size / 2) else p_size end as x "
            "from @part join @orders on p_partkey = o_orderkey",
            "x = Float(orders.o_totalprice) * (Float(part.p_size) / 2) if part.p_size > 1 "
            "else Float(part.p_size)\n",
            ZERO_DUCKDB,
        ),
        # M01, M02, M06: the REAL of a Decimal column is its value; arithmetic rounds.
        (
            "sqlite",
            "select sum(l_quantity * 1.5) as s from @lineitem where l_tax < 0.5",
            "    where l_tax < 0.5\n    select:\n        s = sum(l_quantity * 1.5) if count(l_quantity * 1.5) > 0 else None\n",
            BINARY64,
        ),
        (
            "sqlite",
            "select 0.06 + 0.01 as x from @part",
            "        x = 0.06 + 0.01\n",
            BINARY64,
        ),
        (
            "sqlite",
            "select 0.06 + 0.02 as x from @part",
            "        x = 0.06 + 0.02\n",
            None,
        ),
        # A constant that binary64 holds stands beside an amount, however it is written, and
        # beside a Float with all digits of its own.
        (
            "sqlite",
            "select l_tax from @lineitem where l_tax <= 0.24 / 3 and l_tax > abs(0.25 - 0.5)",
            "        l_tax <= 0.24 / 3\n        l_tax > abs(0.25 - 0.5)\n",
            ("quotient_places", "sqlite"),
        ),
        (
            "sqlite",
            "select case when p_size > 1 then 2.0 else 1 - 1 end / 2 as h from @part",
            "        h = (2.0 if p_size > 1 else 1 - 1) / 2\n",
            ZERO_SQLITE,
        ),
        *(
            (
                dialect,
                "select avg(o_totalprice) as a from @orders",
                "        a = avg(o_totalprice)\n",
                ("quotient_places", dialect),
            )
            for dialect in BARE
        ),
        # A 0 in the place of an amount changes no quotient.
        (
            "sqlite",
            "select sum(case when o_orderdate < '1995-01-01' then o_totalprice else 0 end) "
            "/ count(*) as a from @orders",
            '        a = (sum(o_totalprice if o_orderdate < "1995-01-01" else 0)'
            ' if count(o_totalprice if o_orderdate < "1995-01-01" else 0) > 0 else None) / count()\n',
            BINARY64,
        ),
        # M09
        (
            "sqlite",
            "select p_size from @part where p_name like 'PRO_o!%'",
            '    where lower(p_name) like "pro_o!!%"\n',
            ("like_case", "PRAGMA case_sensitive_like is off"),
        ),
        (
            "sqlite",
            "select p_size from @part where p_name not like '%1_'",
            '    where p_name not like "%1_"\n',
            ("text_collation", "p_name (not stated)"),
        ),
        (
            "duckdb",
            "select p_size from @part where p_name like 'PRO\\%'",
            '    where p_name like "PRO\\\\%"\n',
            ("text_collation", "p_name (not stated)"),
        ),
        # M13: SQLite's own calendar.
        (
            "sqlite",
            "select o_custkey from @orders "
            "where o_orderdate >= date('1996-01-31', '+1 month')",
            '    where o_orderdate >= "1996-03-02"\n',
            None,
        ),
        (
            "sqlite",
            "select o_custkey from @orders "
            "where o_orderdate >= date('1996-02-29', '1 YEARS', '-1 day')",
            '    where o_orderdate >= "1997-02-28"\n',
            None,
        ),
        (
            "duckdb",
            "select o_custkey from @orders "
            "where o_orderdate >= date '1996-01-31' + interval 1 month",
            '    where o_orderdate >= "1996-02-29"\n',
            None,
        ),
        # M14
        (
            "sqlite",
            "select cast(strftime('%Y', o_orderdate) as integer) as y, count(*) as n "
            "from @orders group by y",
            "    let y = year(o_orderdate)\n    group by y\n",
            None,
        ),
        (
            "sqlite",
            "select strftime('%Y', o_orderdate) as y from @orders",
            "        y = Text(year(o_orderdate))\n",
            ("year_digits", "every year has four digits"),
        ),
        (
            "sqlite",
            "select strftime('%m', o_orderdate) as m from @orders",
            "        m = substr(Text(month(o_orderdate) + 100), 2, 2)\n",
            None,
        ),
        # A word that is a keyword of some dialect is a name of this one.
        (
            "duckdb",
            "select year(o_orderdate) as year from @orders",
            "        year = year(o_orderdate)\n",
            None,
        ),
        (
            "sqlite",
            "select o_custkey as value from main.@orders",
            "        value = o_custkey\n",
            None,
        ),
        # Also as a CTE and, after AS, as the alias of a table.
        *(
            (
                dialect,
                "with final as (select o_custkey as id from @orders), "
                "source as (select id from final) "
                "select day.id from source as day",
                "    let final:\n        from orders\n        select:\n            id = o_custkey\n",
                None,
            )
            for dialect in ("duckdb", "sqlite")
        ),
        # Only PostgreSQL tells the cases of a name apart.
        *(
            (
                dialect,
                "select -P_SIZE as P_Size from @part order by p_size",
                "        P_Size = -p_size\n    order by P_Size\n",
                ("number_range", "signed 64 bits") if dialect == "sqlite" else None,
            )
            for dialect in ("mysql", "duckdb", "sqlite")
        ),
    ],
)
def test_a_dialect_has_forms_of_its_own(
    tmp_path: Path, dialect: str, sql: str, line: str, premise: tuple[str, str] | None
):
    assert line in written(tmp_path, dialect, sql)
    found = {p for p in premises(tmp_path) if p[0] not in ("null_order", "total_range")}
    assert premise in found if premise else not found


def test_a_sqlite_time_that_is_kept_as_an_integer_is_no_output(tmp_path: Path) -> None:
    space = Space(tmp_path, "sqlite")
    space.contract["sources"][0]["fields"][1]["representation"] = {
        "storage": {"kind": "sqlite_instant_integer_us"},
        "domain": {"kind": "instant"},
        "nullable": False,
    }
    found = space.refusal("SELECT id, occurred_at FROM events")
    assert (found["code"], found["column"]) == ("PIE-M1004", 12)
    assert found["detail"] == "sql_type_unrepresentable"
    sql = "SELECT id FROM events ORDER BY occurred_at DESC"
    space.converts(sql, "id")
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE events (id INTEGER, occurred_at INTEGER)")
        rows = [(1, 1706743800000000), (2, 1706743900000000), (3, -5)]
        db.executemany("INSERT INTO events VALUES (?, ?)", rows)
        assert db.execute("SELECT id, occurred_at FROM events").fetchall() == rows
        converted = space.bytes("generated.sql").decode()
        assert db.execute(converted).fetchall() == db.execute(sql).fetchall()


def test_sqlite_can_sort_a_union_by_another_output_than_the_first_querys(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "sqlite")
    # Two tables of the first query have an `id`, so SQLite takes that of the second query.
    sql = (
        "SELECT a.id, 10 * b.id AS n FROM events AS a JOIN events AS b ON a.id = b.id "
        "UNION ALL SELECT 4 - id, id FROM events ORDER BY id"
    )
    found = space.refusal(sql)
    assert (found["code"], found["construct"]) == ("PIE-M1002", "ORDER BY item")
    assert found["column"] == sql.rindex("id") + 1
    labelled = sql.replace("a.id,", "a.id AS id,")
    space.converts(labelled, "id", "n")
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE events (id INTEGER, occurred_at TEXT)")
        db.execute("INSERT INTO events VALUES (1, ''), (2, ''), (3, '')")
        assert [n for _, n in db.execute(sql)] == [1, 2, 3, 10, 20, 30]
        for text in (labelled, space.bytes("generated.sql").decode()):
            assert [key for key, _ in db.execute(text)] == [1, 1, 2, 2, 3, 3]


def test_sqlite_reads_a_cte_in_its_own_query_and_in_those_before_it(
    tmp_path: Path,
) -> None:
    space = Space(tmp_path, "sqlite")
    add_source(space.contract, "archive", 1)
    with contextlib.closing(sqlite3.connect(":memory:")) as db:
        for table, keys in (("events", (1, 2, 3)), ("archive", (1, 7))):
            db.execute(f"CREATE TABLE {table} (id INTEGER, occurred_at TEXT)")
            rows = [(key,) for key in keys]
            db.executemany(f"INSERT INTO {table} VALUES (?, '')", rows)
        for sql, original, meant in (
            (
                "WITH events AS (SELECT id FROM archive UNION SELECT id FROM events) "
                "SELECT id FROM events ORDER BY id",
                [1, 7],
                [1, 2, 3, 7],
            ),
            (
                "WITH a AS (SELECT id FROM events), events AS (SELECT id FROM archive) "
                "SELECT a.id FROM a JOIN events AS e ON e.id = a.id ORDER BY a.id",
                [1, 7],
                [1],
            ),
        ):
            found = space.refusal(sql)
            assert (found["code"], found["construct"]) == ("PIE-M1002", "table")
            assert found["column"] == sql.index("events)") + 1
            assert "main." in found["suggestion"]
            assert [key for (key,) in db.execute(sql)] == original
            table = sql.replace("FROM events)", "FROM main.events)")
            space.converts(table, "id")
            for text in (table, space.bytes("generated.sql").decode()):
                assert [key for (key,) in db.execute(text)] == meant
            space.program()


def test_duckdb_groups_by_each_spelling_of_a_key(tmp_path: Path) -> None:
    duckdb = pytest.importorskip("duckdb", reason="it runs both queries")
    space = Space(tmp_path, "duckdb")
    source = space.contract["sources"][0]
    del source["fields"][1:]
    add_decimal(space.contract, "amount", 12, 2)
    table, key = source["relation"]["name"], source["fields"][0]["column"]
    sql = (
        f"SELECT {key} AS k, count(*) AS n FROM {table} AS v "
        f"GROUP BY GROUPING SETS (({key}), (v.{key}, amount))"
    )
    found = space.refusal(sql)
    assert found["construct"] == "ambiguous subtotal key"
    assert found["column"] == sql.index(f"v.{key}") + 1
    alike = sql.replace(f"v.{key}", key)
    space.converts(alike, "k", "n")
    with contextlib.closing(duckdb.connect()) as db:
        db.execute(f"CREATE TABLE {table} ({key} BIGINT, amount DECIMAL(12, 2))")
        layout = f"SELECT {key} AS c0, amount AS c1 FROM {table}"
        db.execute(f"CREATE TEMP VIEW pietto_arrow_0 AS {layout}")
        db.execute(f"INSERT INTO {table} VALUES (4, 1), (4, 2)")
        generated = space.bytes("generated.sql").decode()
        rows = [(4, 1), (4, 1), (4, 2)]
        apart = [(4, 1), (4, 1), (None, 2)]
        for text, expected in ((sql, apart), (alike, rows), (generated, rows)):
            assert sorted(db.execute(text).fetchall(), key=str) == expected


def test_a_total_of_duckdb_leaves_no_place_for_a_finer_value(tmp_path: Path) -> None:
    duckdb = pytest.importorskip("duckdb", reason="it runs both queries")
    space = Space(tmp_path, "duckdb")
    source = space.contract["sources"][0]
    del source["fields"][1:]
    add_decimal(space.contract, "amount", 12, 2)
    table = source["relation"]["name"]
    with contextlib.closing(duckdb.connect()) as db:
        db.execute(f"CREATE TABLE {table} (k BIGINT, amount DECIMAL(12, 2))")
        layout = f"SELECT k AS c0, amount AS c1 FROM {table}"
        db.execute(f"CREATE TEMP VIEW pietto_arrow_0 AS {layout}")
        # A total that no row reads gives the type too.
        for values in ("sum(amount), 0.125", "0.125, sum(amount)"):
            sql = f"SELECT coalesce({values}) AS v FROM {table}"
            found = space.refusal(sql)
            assert (found["code"], found["column"]) == ("PIE-M1002", 8)
            assert "CAST(SUM(amount) AS DECIMAL(18, 2))" in found["suggestion"]
            cast = sql.replace("sum(amount)", "CAST(SUM(amount) AS DECIMAL(18, 2))")
            space.converts(cast, "v")
            converted = space.bytes("generated.sql").decode()
            for text, value in ((sql, "0.13"), (cast, "0.125"), (converted, "0.125")):
                assert db.execute(text).fetchall() == [(Decimal(value),)]
            space.program()


@pytest.mark.parametrize("dialect", BARE)
def test_a_label_has_the_letters_that_the_engine_shows(
    tmp_path: Path, dialect: str
) -> None:
    """The statement shows the letters of the table, and SQLite those of a query within."""
    space = Space(tmp_path, dialect)
    table = space.contract["sources"][0]["relation"]["name"]
    column = space.contract["sources"][0]["fields"][0]["column"]
    upper = column.upper()
    if dialect == "duckdb":
        duckdb = pytest.importorskip("duckdb", reason="it runs both queries")
        connection = duckdb.connect()
    else:
        connection = sqlite3.connect(":memory:")
    with contextlib.closing(connection) as db:
        db.execute(f"CREATE TABLE {table} ({column} INTEGER)")
        if dialect == "duckdb":
            layout = f"SELECT {column} AS c0 FROM {table}"
            db.execute(f"CREATE TEMP VIEW pietto_arrow_0 AS {layout}")
        for sql in (
            f"SELECT {upper} FROM {table}",
            f"SELECT q.{column} FROM (SELECT {upper} FROM {table}) AS q",
            f"WITH q AS (SELECT {upper} FROM {table}) SELECT * FROM q",
            f"SELECT KEY_ FROM (SELECT {column} AS key_ FROM {table}) AS q",
        ):
            label = db.execute(sql).description[0][0]
            space.converts(sql, label)
            generated = space.bytes("generated.sql").decode()
            assert db.execute(generated).description[0][0] == label, sql
            space.program()


@pytest.mark.parametrize("dialect", ("postgres", "mysql", "duckdb", "sqlite"))
def test_a_byte_order_mark_is_no_part_of_the_sql(tmp_path: Path, dialect: str) -> None:
    space = Space(tmp_path, dialect)
    source = space.contract["sources"][0]
    parts = [source["relation"]["namespace"], source["relation"]["name"]]
    table = ".".join(parts[dialect in BARE :])
    column = source["fields"][0]["column"]
    sql = f"\ufeffSELECT {column} FROM {table}"
    review = space.converts(sql, column)
    assert review["source"]["sql_sha256"] == sha256(sql.encode()).hexdigest()
    assert review["outline"]["blocks"][0]["select"] == [column]
    [first] = [c for c in review["certificates"] if c["construct"] == "SELECT item"]
    assert first["sql"]["start"] == [1, 8]
    space.program()
    found = space.refusal(sql + f" WHERE {column} % 2 = 1")
    assert found["construct"] == "operator"
    assert found["column"] == len(sql) + len(" WHERE ")
    # One within the text is no such mark.
    space.refuses(sql.replace("FROM", "\ufeffFROM"), "SQL text", "PIE-M1001")
    scan = cli.run(
        *("import", "scan", tmp_path / "report.sql"),
        *("--dialect", dialect, "--format", "json"),
    )
    assert scan.json["files"][0]["status"] == "sql_syntax"
    (tmp_path / "report.sql").write_bytes(sql.encode())
    scan = cli.run(
        *("import", "scan", tmp_path / "report.sql"),
        *("--dialect", dialect, "--format", "json"),
    )
    [file] = scan.json["files"]
    assert (file["status"], file["queries"]) == ("parsed_unbound", 1)
    assert file["sha256"] == sha256(sql.encode()).hexdigest()


def test_the_importer_takes_no_name_that_the_contract_has(tmp_path: Path) -> None:
    space = Space(tmp_path, "sqlite")
    source = space.contract["sources"][0]
    source["selector"]["name"] = "ImportedRow1"
    source["fields"][1].update(name="imported_key", column="imported_key")
    source["fields"][1]["representation"] = source["fields"][0]["representation"]
    (tmp_path / "schema.sql").write_text(
        "CREATE TABLE events (id INTEGER PRIMARY KEY, imported_key INTEGER NOT NULL);",
        "utf-8",
    )
    sql = "SELECT imported_key FROM events ORDER BY id LIMIT 3"
    space.converts(sql, "imported_key", options=("--from", "schema.sql"))
    module = space.program()
    assert "    imported_key: Int\n    imported_key_2 = unique(id)\n" in module
    assert "source ImportedRow1: ImportedRow2 = " in module
    # A draft proposes such a name as well.
    run = space.run(sql, "--draft", "--format", "json")
    assert run.code == 1, run.text
    key = "imported_key_2 = unique(id)\n"
    assert f"    # {key}" in space.bytes("main.pietto").decode()


INT64 = ("number_range", "signed 64 bits")
UNITS = ("number_range", "signed 64 bits in units of the last decimal place")
PARTS = ("number_range", "a whole part up to 4 * 10^18")
FINITE = "the finite numbers of binary64"
NONZERO = "the finite numbers that binary64 does not round to 0"


@pytest.mark.parametrize(
    ("dialect", "value", "rows", "premise"),
    [
        *(
            ("duckdb", value, [(-(2**63), 1.0)], INT64)
            for value in ("-sum(n)", "abs(sum(n))", "sum(n) // -1")
        ),
        *(("sqlite", value, [(-(2**63), 1.0)], INT64) for value in ("-n", "n / -1")),
        *(
            ("sqlite", value, [(10**18, 1.0)], UNITS)
            for value in (
                "coalesce(n, 0.5)",
                "nullif(n, 0.5)",
                "CASE WHEN n > 0 THEN n ELSE 0.5 END",
                "CASE WHEN max(n) > sum(p) THEN 1 ELSE 0 END",
                "CASE WHEN n IN (p, 9223372036854775807) THEN 1 ELSE 0 END",
            )
        ),
        *(
            ("sqlite", value, [(5 * 10**18, 1.0)], PARTS)
            for value in (
                "CASE WHEN n > p / 3 THEN 1 ELSE 0 END",
                "CASE WHEN n > 9 THEN n ELSE p / 3 END",
                "nullif(p / 3, n)",
            )
        ),
        *(
            (dialect, value, [(1, 1e308), (2, 1e308)], premise)
            for dialect in BARE
            for value, premise in [
                ("max(f) * max(f)", ("number_range", NONZERO)),
                ("sum(f)", ("total_range", FINITE)),
                ("avg(f)", ("total_range", FINITE)),
            ]
        ),
        *(
            (dialect, value, [(1, 5e-324)], ("number_range", NONZERO))
            for dialect in BARE
            for value in ("max(f) * max(f)", "max(f) / 4")
        ),
    ],
)
def test_a_range_ends_where_the_engine_goes_on_and_pietto_fails(
    tmp_path: Path,
    dialect: str,
    value: str,
    rows: list[tuple[int, float]],
    premise: tuple[str, str],
) -> None:
    space = Space(tmp_path, dialect)
    source = space.contract["sources"][0]
    number = source["fields"][0]["representation"]
    real = {
        "storage": {"kind": "arrow_float64" if dialect == "duckdb" else "sqlite_real"},
        "nullable": False,
        "domain": {"kind": "finite_float", "format": "binary64"},
    }
    digits = {"precision": 12, "scale": 2}
    amount = {
        "storage": {"kind": "arrow_decimal128", **digits}
        if dialect == "duckdb"
        else {"kind": "sqlite_decimal_real"},
        "nullable": False,
        "domain": {"kind": "decimal", **digits},
    }
    columns = [("n", number), ("f", real), ("p", amount)]
    source["fields"] = [
        {"ordinal": ordinal, "name": name, "column": name, "representation": held}
        for ordinal, (name, held) in enumerate(columns)
    ]
    table = source["relation"]["name"]
    original = f"SELECT {value} AS v FROM {table}"
    space.converts(original, "v")
    assert premise in premises(tmp_path)
    converted = space.bytes("generated.sql").decode()
    if dialect == "duckdb":
        duckdb = pytest.importorskip("duckdb", reason="it runs both queries")
        connection, failure = duckdb.connect(), duckdb.Error
    else:
        connection, failure = sqlite3.connect(":memory:"), sqlite3.Error
    with contextlib.closing(connection) as db:
        stored = "DECIMAL(12, 2)" if dialect == "duckdb" else "REAL"
        db.execute(f"CREATE TABLE {table} (n BIGINT, f DOUBLE, p {stored})")
        if dialect == "duckdb":
            layout = f"SELECT n AS c0, f AS c1, p AS c2 FROM {table}"
            db.execute(f"CREATE TEMP VIEW pietto_arrow_0 AS {layout}")
        db.execute(f"INSERT INTO {table} VALUES (3, 0.5, 3)")
        both = (db.execute(text).fetchall() for text in (original, converted))
        [(left,)], [(right,)] = both
        assert Decimal(str(left)) == Decimal(str(right))
        db.execute(f"DELETE FROM {table}")
        db.executemany(f"INSERT INTO {table} VALUES (?, ?, 3)", rows)
        [(kept,)] = db.execute(original).fetchall()
        assert kept is not None
        with pytest.raises(failure, match="overflow|underflow|Conversion Error"):
            db.execute(converted).fetchall()


def test_sqlite_integer_division_requires_a_nonzero_divisor_and_in_range_result(
    tmp_path: Path,
) -> None:
    sql = "select p_size / p_partkey as h from @part"
    assert "        h = p_size / p_partkey\n" in written(tmp_path, "sqlite", sql)
    assert {ZERO_SQLITE, INT64} <= premises(tmp_path)


@pytest.mark.parametrize(
    ("dialect", "sql", "detail", "construct"),
    [
        # 0.06 + 0.01 is 0.06999999999999999 in SQLite: the row at 0.07 would come or go.
        (
            "sqlite",
            "select l_tax from @lineitem where l_discount <= 0.06 + 0.01",
            "sql_construct_not_admitted",
            "operator",
        ),
        (
            "sqlite",
            "select l_tax from @lineitem where l_discount in (0.5, 0.1234567890123456)",
            "sql_construct_not_admitted",
            "IN list",
        ),
        # The same of a quotient, and of a constant that another form passes on.
        *(
            (
                "sqlite",
                f"select l_tax from @lineitem where l_discount {test}",
                "sql_construct_not_admitted",
                construct,
            )
            for test, construct in [
                ("<= 0.21 / 3", "operator"),
                ("< 1.0 / 3", "operator"),
                ("in (0.5, 2.1 / 3)", "IN list"),
                ("between 0.14 / 2 and 0.21 / 3", "BETWEEN"),
                ("<= abs(0.06 + 0.01)", "operator"),
                ("<= coalesce(0.06 + 0.01, 1)", "operator"),
                ("<= case when l_tax > 0 then 0.06 + 0.01 else 1 end", "operator"),
                ("in (select 0.06 + 0.01 as top from @lineitem)", "IN subquery"),
                ("<= (select max(0.06 + 0.01) as top from @lineitem)", "operator"),
            ]
        ),
        (
            "sqlite",
            "with p as (select 0.06 as mid, l_discount from @lineitem) "
            "select l_discount from p where l_discount <= mid + 0.01",
            "sql_construct_not_admitted",
            "operator",
        ),
        # A row with 1 has the integer quotient 1 / 2 = 0.
        (
            "sqlite",
            "select case when l_tax > 0 then l_tax else 1 end / 2 as h from @lineitem",
            "sql_construct_not_admitted",
            "operator",
        ),
        (
            "sqlite",
            "select sum(coalesce(l_tax, 1)) / count(*) as h from @lineitem",
            "sql_construct_not_admitted",
            "operator",
        ),
        (
            "sqlite",
            "select o_custkey from @orders where o_orderdate > date('now')",
            "sql_literal_out_of_range",
            "function call",
        ),
        (
            "sqlite",
            "select o_custkey from @orders where o_orderdate > date('1996-01-01', 'weekday 0')",
            "sql_construct_not_admitted",
            "date modifier",
        ),
        # sqlparser does not know it; read as an alias, the word would leave an inner JOIN.
        (
            "duckdb",
            "select o_custkey from @orders asof join @customer on o_custkey >= c_custkey",
            "sql_parse_failed",
            None,
        ),
        (
            "duckdb",
            "select p_size from @part where p_name ilike 'a%'",
            "sql_construct_not_admitted",
            "LIKE",
        ),
        # DuckDB rounds the binary64 value of an average, and a tie by it.
        (
            "duckdb",
            "select round(avg(l_tax) * 2, 2) as r from @lineitem",
            "sql_construct_not_admitted",
            "function call",
        ),
        (
            "duckdb",
            "select cast(l_tax / 3 as decimal(12, 2)) as r from @lineitem",
            "sql_construct_not_admitted",
            "CAST",
        ),
        # Without AS the word may be the operator of a join.
        (
            "duckdb",
            "select day.p_size from @part day",
            "sql_construct_not_admitted",
            "table",
        ),
    ],
)
def test_a_form_that_has_another_value_there_is_refused(
    tmp_path: Path, dialect: str, sql: str, detail: str, construct: str | None
):
    run = convert_tpch(tmp_path, dialect, sql)
    assert run.code == 1, run.text
    [found] = run.json["diagnostics"]
    assert found["detail"] == detail, found
    assert construct in (None, found["construct"]), found


@pytest.mark.parametrize(
    ("dialect", "declared", "named"),
    [
        ("duckdb", "TEXT", "(not stated)"),
        ("duckdb", "TEXT COLLATE NOCASE.NOACCENT", "NOCASE.NOACCENT"),
        # DuckDB compares its value, however a constant spells it.
        ("duckdb", "UUID", "UUID"),
        ("sqlite", "TEXT", "(not stated)"),
        ("sqlite", "TEXT COLLATE NOCASE", "NOCASE"),
    ],
)
def test_a_comparison_rests_on_the_collation_that_the_schema_declares(
    tmp_path: Path, dialect: str, declared: str, named: str
):
    sql = "select p_size from @part where p_brand = 'Brand#12'"
    schema = tpch_schema(dialect, ["part"]).replace("p_brand TEXT", "p_brand text")
    schema = schema.replace("p_brand text", f"p_brand {declared}")
    (tmp_path / "declared.sql").write_text(schema, encoding="utf-8")
    run = convert_tpch(tmp_path, dialect, sql, "--from", "declared.sql", keys=False)
    assert run.code == 0, run.text
    assert premises(tmp_path) == {("text_collation", f"p_brand {named}")}


@pytest.mark.parametrize("dialect", BARE)
def test_a_schema_that_writes_a_table_in_other_letters_gives_its_key(
    tmp_path: Path, dialect: str
):
    sql = "select o_orderkey from @orders order by o_orderkey limit 2"
    schema = tpch_schema(dialect, ["orders"]).replace("orders", "Orders")
    (tmp_path / "upper.sql").write_text(schema, encoding="utf-8")
    run = convert_tpch(tmp_path, dialect, sql, "--from", "upper.sql", keys=False)
    assert run.code == 0, run.text
    review = json.loads((tmp_path / "converted" / "review.json").read_text("utf-8"))
    [table] = review["source"]["tables"]
    assert [key["fields"] for key in table["unique"]] == [["o_orderkey"]]


def test_sqlite_reads_a_constant_beside_a_float_with_all_its_digits(tmp_path: Path):
    sql = "select l_tax from @lineitem where l_tax >= 3.141592653589793"
    assert "    where l_tax >= 3.141592653589793\n" in written(
        tmp_path, "sqlite", sql, money="sqlite_real"
    )
    beside_an_amount = tmp_path / "amount"
    beside_an_amount.mkdir()
    run = convert_tpch(beside_an_amount, "sqlite", sql)
    [found] = run.json["diagnostics"]
    assert "at most 15 digits" in found["suggestion"]


def test_duckdb_rounds_a_double_and_the_hint_leads_to_pietto(tmp_path: Path):
    sql = "select cast(avg(l_tax) as decimal(12, 2)) as r from @lineitem"
    [found] = convert_tpch(tmp_path, "duckdb", sql).json["diagnostics"]
    assert (found["construct"], found["detail"]) == (
        "CAST",
        "sql_construct_not_admitted",
    )
    assert "DOUBLE" in found["message"] and "ROUND(" not in found["suggestion"]
    # What the hint says: the module without the cast, and Pietto's own rounding in it.
    text = written(tmp_path, "duckdb", "select avg(l_tax) as r from @lineitem")
    module = tmp_path / "converted" / "main.pietto"
    program = module.read_text("utf-8")
    assert "        r = avg(l_tax)\n" in text
    module.write_text(program.replace("avg(l_tax)", "round(avg(l_tax), 2)"), "utf-8")
    checked = cli.run("check", "--project", tmp_path / "converted")
    assert checked.code == 0, checked.text


def test_sqlite_folds_set_operations_from_the_left(tmp_path: Path) -> None:
    contract = example("sqlite")
    ids = {"events": (1, 2, 3, 3), "b": (3, 4), "c": (1, 3, 5)}
    for position, name in enumerate(ids):
        if name != "events":
            add_source(contract, name, position)
    contract["sources"].sort(key=lambda source: source["selector"]["name"])
    space = Space(tmp_path, "sqlite", contract)
    a, b, c = (f"SELECT id FROM {name}" for name in ids)
    with contextlib.closing(sqlite3.connect(":memory:")) as database:
        for name, rows in ids.items():
            database.execute(f"CREATE TABLE {name} (id INTEGER, occurred_at TEXT)")
            database.executemany(
                f"INSERT INTO {name} VALUES (?, '')", [(row,) for row in rows]
            )
        for sql, rows in [
            (f"{a} UNION {b} INTERSECT {c}", [1, 3]),
            (f"{a} UNION ALL {b} INTERSECT {c}", [1, 3]),
            (f"{a} EXCEPT {b} INTERSECT {c}", [1]),
            (f"{b} INTERSECT {c} UNION {a}", [1, 2, 3]),
            (f"{b} UNION {c} INTERSECT {a} UNION ALL {b} INTERSECT {c}", [1, 3]),
            (f"SELECT id FROM ({b} UNION {a} INTERSECT {c}) AS u", [1, 3]),
            (f"WITH u AS ({a} EXCEPT {b} INTERSECT {c}) SELECT id FROM u", [1]),
        ]:
            space.converts(sql, "id")
            generated = space.bytes("generated.sql").decode()
            for text in (sql, generated):
                assert sorted(database.execute(text)) == [(row,) for row in rows], text
            space.program()


def test_sqlite_compares_a_time_as_text_and_a_flag_as_a_number(tmp_path: Path):
    space = Space(tmp_path, "sqlite")
    fields = space.contract["sources"][0]["fields"]
    fields.append(
        {
            "ordinal": len(fields),
            "name": "active",
            "column": "active",
            "representation": {
                "storage": {"kind": "sqlite_bool01"},
                "domain": {"kind": "bool01"},
                "nullable": True,
            },
        }
    )
    for test, line in [
        ("occurred_at >= '2024-01-31'", 'occurred_at >= "2024-01-31 00:00:00"'),
        ("'2024-01-31' > occurred_at", '"2024-01-31 00:00:00" > occurred_at'),
        (
            "occurred_at = '2024-01-31 10:00:00.000000'",
            'occurred_at == "2024-01-31 10:00:00.000000"',
        ),
        ("active = 1", "active == True"),
        ("0 <> active", "False != active"),
    ]:
        space.converts(f"SELECT id FROM events WHERE {test}", "id")
        assert f"    where {line}\n" in space.program()
    for test in [
        "occurred_at <= '2024-01-31'",
        "occurred_at = '2024-01-31 10:00:00'",
        "occurred_at between '2024-01-01' and '2024-01-31'",
    ]:
        found = space.refusal(f"SELECT id FROM events WHERE {test}")
        assert found["detail"] == "sql_literal_out_of_range"
        assert "six decimal places" in found["message"]
    space.refuses("SELECT id FROM events WHERE active > 0", "operator")


NATIONS = (
    f"select r_name, n_name, {REVENUE} as revenue from @lineitem "
    "join @orders on o_orderkey = l_orderkey join @customer on c_custkey = o_custkey "
    "join @nation on n_nationkey = c_nationkey join @region on r_regionkey = n_regionkey "
)


def test_a_subtotal_sort_does_not_hide_the_key_in_having(tmp_path: Path):
    space = Space(tmp_path, "duckdb")
    field = space.contract["sources"][0]["fields"][0]
    field["name"] = field["column"] = "order_key"
    field["representation"]["nullable"] = False
    space.converts(
        "SELECT COUNT(*) AS n FROM visits GROUP BY ROLLUP(order_key) "
        "HAVING order_key > 0 ORDER BY GROUPING(order_key)",
        "n",
    )
    query = space.program()
    assert (
        "order_key_2 = grouping_id(order_key)\n        having order_key > 0\n" in query
    )
    assert query.endswith("    order by order_key_2\n")


def test_a_report_with_subtotals_converts(tmp_path: Path):
    """The order of the totals reads GROUPING, which no output shows. MySQL has no total of an
    empty input."""
    (tmp_path / "postgres").mkdir()
    query = written(
        tmp_path / "postgres",
        "postgres",
        f"{NATIONS} group by rollup (r_name, n_name) "
        "order by r_name nulls last, n_name nulls last",
    )
    assert "    group by rollup(region.r_name, nation.n_name)\n" in query
    assert query.endswith("    order by r_name, n_name\n")
    query = written(
        tmp_path,
        "mysql",
        f"{NATIONS} group by r_name, n_name with rollup "
        "order by grouping(r_name), r_name, grouping(n_name), n_name",
    )
    below, above = query.split("    from groups\n")
    assert below.startswith("    let groups:\n        from lineitem\n")
    assert below.endswith(
        "            order_key = grouping_id(region.r_name)\n"
        "            order_key_2 = grouping_id(nation.n_name)\n"
        "        having count() > 0\n"
    )
    assert above == (
        "    select:\n        r_name\n        n_name\n        revenue\n"
        "    order by order_key, r_name nulls first, order_key_2, n_name nulls first\n"
    )
    formatted = cli.run("fmt", "--check", "main.pietto", cwd=tmp_path / "converted")
    assert formatted.code == 0, query


@pytest.mark.parametrize(
    ("dialect", "sql", "line"),
    [
        (
            "postgres",
            "select p_brand, p_type, count(*) as n from @part "
            "group by grouping sets ((p_brand, p_type), (p_brand), ()) having grouping(p_brand) = 0",
            "    group by grouping sets((p_brand, p_type), (p_brand), ())\n",
        ),
        (
            "postgres",
            "select p_brand, count(*) as n from @part group by cube (p_brand, p_type), p_size",
            "    group by cube(p_brand, p_type), p_size\n",
        ),
        # Two keys in one step have no form in Pietto.
        (
            "postgres",
            "select p_brand, count(*) as n from @part group by rollup ((p_brand, p_type), p_size)",
            "    group by grouping sets((p_brand, p_type, p_size), (p_brand, p_type), ())\n",
        ),
        (
            "mysql",
            "select case when grouping(p_brand) = 1 then 'All' else p_brand end as b, "
            "count(*) as n from @part group by p_brand with rollup",
            '        b = "All" if grouping_id(p_brand) == 1 else p_brand\n',
        ),
        # A key that is never NULL is NULL in a total alone.
        (
            "mysql",
            "select coalesce(p_brand, 'All') as b, count(*) as n from @part "
            "group by p_brand with rollup having sum(p_size) > 9 order by b",
            "    having sum(p_size) > 9 and count() > 0\n",
        ),
        (
            "postgres",
            "with w as (select p_brand, p_type, grouping(p_type) as g, count(*) as n "
            "from @part group by rollup (p_brand, p_type)) "
            "select p_brand, sum(n) as n from w where g = 0 group by p_brand",
            "    where g == 0\n    group by p_brand\n",
        ),
        (
            "postgres",
            "select p_brand, count(*) filter (where p_size > 9) as n from @part "
            "group by rollup (p_brand)",
            "        n = count(1 if p_size > 9 else None)\n",
        ),
    ],
)
def test_subtotals_keep_their_form(tmp_path: Path, dialect: str, sql: str, line: str):
    assert line in written(tmp_path, dialect, sql)


@pytest.mark.parametrize(
    ("dialect", "sql", "code", "construct", "hint"),
    [
        # Both the total and the group of NULL would be 'All'.
        (
            "postgres",
            "select coalesce(n_name, 'All') as n, count(*) as c from @customer "
            "left join @nation on n_nationkey = c_nationkey group by rollup (n_name)",
            "PIE-S2390",
            "function call",
            "CASE WHEN GROUPING(x) = 1 THEN 'All'",
        ),
        (
            "postgres",
            "select p_brand, count(*) as n from @part group by p_brand, rollup (p_brand, p_type)",
            "PIE-S2317",
            "grouping set",
            None,
        ),
        (
            "postgres",
            "select count(*) as n from @part, @nation group by cube (p_partkey, p_name, p_brand, "
            "p_type, p_size, p_container, n_nationkey, n_name, n_regionkey)",
            "PIE-S2394",
            "grouping set",
            None,
        ),
        (
            "postgres",
            "select count(*) as n from @part group by grouping sets (rollup (p_brand, p_type), p_size)",
            "PIE-M1002",
            "grouping set within another",
            "GROUPING SETS ((a, b), (a), ())",
        ),
        # The rows of two sets hold each part twice.
        (
            "mysql",
            "select sum(n) as n from (select p_brand, count(*) as n from @part "
            "group by p_brand with rollup) as w",
            "PIE-S2333",
            "function call",
            None,
        ),
        # DuckDB takes the two for two keys, and PostgreSQL two outputs that show one column.
        (
            "duckdb",
            "select p_brand, count(*) as n from @part p "
            "group by grouping sets ((p_brand), (p.p_brand, p_type))",
            "PIE-M1002",
            "ambiguous subtotal key",
            "repeat the key exactly",
        ),
        (
            "postgres",
            "select p_brand as a, p_brand as b, count(*) as n from @part "
            "group by grouping sets ((1), (2, p_type))",
            "PIE-M1002",
            "ambiguous subtotal key",
            "repeat the key exactly",
        ),
        # In HAVING the server knows no key that is an expression.
        (
            "mysql",
            "select count(*) as n from @part group by p_size + 1 with rollup "
            "having grouping(p_size + 1) = 0",
            "PIE-M1002",
            "GROUPING argument",
            "compute the key in a CTE",
        ),
    ],
)
def test_subtotals_that_do_not_convert_say_why(
    tmp_path: Path,
    dialect: str,
    sql: str,
    code: str,
    construct: str,
    hint: str | None,
):
    run = convert_tpch(tmp_path, dialect, sql)
    assert run.code == 1, run.text
    found = run.json["diagnostics"][0]
    assert (found["code"], found["construct"]) == (code, construct), found
    assert hint is None or hint in found["suggestion"], found


def test_a_review_names_the_rows_that_mysql_computes_wrongly(tmp_path: Path):
    written(
        tmp_path,
        "mysql",
        "select p_size + count(*) as n from @part group by p_size with rollup",
    )
    premise = ("rollup_values", "a key and a total in one expression")
    assert premise in premises(tmp_path)
    count = tmp_path / "count"
    count.mkdir()
    written(
        count,
        "mysql",
        "select p_size, count(p_size) over (partition by p_size) as n from @part "
        "group by p_size with rollup",
    )
    assert premises(count) == {("rollup_values", "a count of a key in a window")}
