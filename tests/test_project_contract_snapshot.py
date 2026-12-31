"""A `pietto.catalog-snapshot.v1` file is read exactly as the catalog query writes it, and the
catalog facts it proves are the ones each target enforces."""

from contextlib import closing
import json
import os
from pathlib import Path
import re
import sqlite3
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract


def top_member(document: dict) -> None:
    document["taken"] = 1


def column_member(document: dict) -> None:
    del contract.relation(document, "public", "region")["columns"][0]["typmod"]


def other_format(document: dict) -> None:
    document["format"] = "pietto.catalog-snapshot.v2"


def text_flag(document: dict) -> None:
    contract.relation(document, "public", "region")["columns"][0]["not_null"] = "yes"


def key_index_unread(document: dict) -> None:
    # The query reads the index of every primary key and unique constraint, and of no other.
    region = contract.relation(document, "public", "region")
    region["constraints"][0]["index_valid"] = None


def foreign_key_index(document: dict) -> None:
    nation = contract.relation(document, "public", "nation")
    nation["constraints"][0]["index_valid"] = True


@pytest.mark.parametrize(
    "change",
    [
        top_member,
        column_member,
        other_format,
        text_flag,
        key_index_unread,
        foreign_key_index,
    ],
    ids=lambda c: c.__name__,
)
def test_another_document_is_refused(tmp_path: Path, change):
    root = contract.project(tmp_path, "postgres")
    run = contract.draft(
        root,
        "postgres",
        "--from",
        contract.write_snapshot(tmp_path, "postgres", change),
    )
    assert run.code == 2
    error = run.json["errors"][0]
    assert error["kind"] == "snapshot_format_mismatch"
    assert error["path"].endswith("catalog.json")


@pytest.mark.parametrize(
    ("text", "kind"),
    [
        ('{"format": 1, "format": 2}', "snapshot_format_mismatch"),
        (
            '{"format": "pietto.catalog-snapshot.v1", "dialect": "postgres", "relations": [1.5]}',
            "snapshot_format_mismatch",
        ),
        ("[" * 40 + "]" * 40, "snapshot_format_mismatch"),
        ("\ufeff{}", "snapshot_format_mismatch"),
        ("not json", "draft_input_not_admitted"),
        (" " * (16 * 1024 * 1024 + 1), "snapshot_limit_exceeded"),
    ],
    ids=["repeated", "fraction", "nested", "bom", "text", "large"],
)
def test_bytes_no_query_writes_are_refused(tmp_path: Path, text: str, kind: str):
    root = contract.project(tmp_path, "postgres")
    path = tmp_path / "bad.json"
    path.write_text(text, encoding="utf-8")
    run = contract.draft(root, "postgres", "--from", path)
    assert (run.code, run.json["errors"][0]["kind"]) == (2, kind)


def test_another_targets_snapshot_and_a_missing_file(tmp_path: Path):
    root = contract.project(tmp_path, "postgres")
    run = contract.draft(
        root, "postgres", "--from", contract.write_snapshot(tmp_path, "mysql")
    )
    assert run.json["errors"][0]["kind"] == "snapshot_dialect_mismatch"
    assert (
        run.json["errors"][0]["message"]
        == "The snapshot is of mysql; --dialect is postgres."
    )
    absent = contract.draft(root, "postgres", "--from", tmp_path / "absent.json")
    assert (absent.code, absent.json["errors"][0]["kind"]) == (
        2,
        "snapshot_format_mismatch",
    )


NULLS = {
    # (dialect, connector, the field each relation's catalog proves not null or not)
    "postgres view": ("postgres", 'postgres.table("extra.v_edge")', ("id", False)),
    "postgres not valid": ("postgres", 'postgres.table("extra.edge")', ("nv", False)),
    # extra.parent has an inheritance child, whose rows a read of the parent returns.
    "postgres no inherit": ("postgres", 'postgres.table("extra.parent")', ("a", False)),
    "postgres inherited": ("postgres", 'postgres.table("extra.parent")', ("b", True)),
    # A foreign table's NOT NULL is not checked, and a read returns its rows: extra.events has
    # one two partitions down and extra.fparent one as an inheritance child.
    "postgres foreign partition": (
        "postgres",
        'postgres.table("extra.events")',
        ("id", False),
    ),
    "postgres foreign child": (
        "postgres",
        'postgres.table("extra.fparent")',
        ("id", False),
    ),
    "postgres partitioned": (
        "postgres",
        'postgres.table("extra.events_near")',
        ("id", True),
    ),
    # No view definition in the snapshot proves a plain projection.
    "mysql view coalesce": ("mysql", 'mysql.table("extra.v_edge")', ("ci", False)),
    "duckdb view": ("duckdb", 'duckdb.arrow("v_edge")', ("id", False)),
    "sqlite rowid alias": ("sqlite", 'sqlite.table("edge")', ("id", True)),
    "sqlite unique column": ("sqlite", 'sqlite.table("edge")', ("k", False)),
    "sqlite text key": ("sqlite", 'sqlite.table("textpk")', ("code", True)),
    "sqlite without rowid": ("sqlite", 'sqlite.table("wr")', ("a", True)),
}


@pytest.mark.parametrize("case", sorted(NULLS))
def test_not_null_is_what_the_target_enforces(tmp_path: Path, case: str):
    dialect, connector, (field, proven) = NULLS[case]
    kind = "Text" if field in ("code", "a", "k") and dialect == "sqlite" else "Int"
    root = cli.project(
        tmp_path,
        {
            "main.pietto": f"shape S:\n    {field}: {kind}\n\nsource s: S = {connector}\n"
        },
    )
    run = contract.draft(
        root, dialect, "--from", contract.write_snapshot(tmp_path, dialect)
    )
    assert run.code == 0
    assert run.json["contract"]["sources"][0]["fields"][0]["column"] == field
    unproven = ("source_null_unproven", "s", field) in contract.details(
        run.json["review"]
    )
    assert unproven is not proven


KEYS = {
    "postgres include index": (
        "postgres",
        'postgres.table("extra.edge")',
        "i4: Int | None",
        True,
    ),
    "postgres unique constraint": (
        "postgres",
        'postgres.table("extra.edge")',
        "t: Text",
        True,
    ),
    # A foreign key of extra.tree itself rests on this index.
    "postgres unique index": (
        "postgres",
        'postgres.table("extra.tree")',
        "id: Int",
        True,
    ),
    "mysql unique key beside a prefix one": (
        "mysql",
        'mysql.table("extra.edge")',
        "k: Text | None",
        True,
    ),
    "mysql expression part": (
        "mysql",
        'mysql.table("extra.edge")',
        "i: Int | None",
        False,
    ),
    "postgres key of a parent": (
        "postgres",
        'postgres.table("extra.parent")',
        "id: Int",
        False,
    ),
    # ALTER TABLE ONLY added both keys: extra.ledger's index stays invalid while one partition's
    # index is not attached, and every partition's index of extra.ledger_done is attached.
    "postgres partitioned key not attached": (
        "postgres",
        'postgres.table("extra.ledger")',
        "id: Int",
        False,
    ),
    "postgres partitioned key attached": (
        "postgres",
        'postgres.table("extra.ledger_done")',
        "id: Int",
        True,
    ),
    "sqlite unique constraint": (
        "sqlite",
        'sqlite.table("edge")',
        "k: Text | None",
        True,
    ),
    "sqlite column without a key": ("sqlite", 'sqlite.table("edge")', "n: Text", False),
}


@pytest.mark.parametrize("case", sorted(KEYS))
def test_only_a_valid_complete_key_proves_a_shape_key(tmp_path: Path, case: str):
    dialect, connector, field, proven = KEYS[case]
    name = field.split(":")[0]
    text = f"shape S:\n    {field}\n    s_key = unique({name})\n\nsource s: S = {connector}\n"
    root = cli.project(tmp_path, {"main.pietto": text})
    run = contract.draft(
        root, dialect, "--from", contract.write_snapshot(tmp_path, dialect)
    )
    assert run.code == 0
    unproven = [i for i in run.json["review"] if i["detail"] == "source_key_unproven"]
    assert (not unproven) is proven


def test_a_snapshot_lists_each_relation_once(tmp_path: Path):
    def twice(document: dict) -> None:
        document["relations"].append(
            json.loads(json.dumps(contract.relation(document, "public", "region")))
        )

    root = contract.project(tmp_path, "postgres")
    run = contract.draft(
        root, "postgres", "--from", contract.write_snapshot(tmp_path, "postgres", twice)
    )
    assert run.json["errors"][0]["kind"] == "snapshot_format_mismatch"
    assert "public.region is listed twice" in run.json["errors"][0]["message"]


# What the owner of a database can put in front of `pg_catalog`: the operators, a function, a type
# and a relation that the query names. Each of them fails the statement that calls it.
TRAP = """
CREATE SCHEMA trap;
CREATE FUNCTION trap.spring(name text) RETURNS boolean LANGUAGE plpgsql AS
  $$ BEGIN RAISE EXCEPTION '% of another role is called', name; END $$;
CREATE FUNCTION trap.current_database() RETURNS name LANGUAGE plpgsql AS
  $$ BEGIN PERFORM trap.spring('a function'); END $$;
CREATE VIEW trap.pg_class AS SELECT * FROM pg_catalog.pg_class WHERE trap.spring('a relation');
DO $do$ DECLARE o record; BEGIN
  FOR o IN SELECT oid, oprname, oprleft::regtype AS l, oprright::regtype AS r, oprresult::regtype AS t
    FROM pg_catalog.pg_operator WHERE oprname IN ('=', '<>', '<', '<=', '>', '->>', '||') AND oprleft <> 0
  LOOP
    BEGIN
      EXECUTE format('CREATE FUNCTION trap.f%s(%s, %s) RETURNS %s LANGUAGE plpgsql AS '
        '$$ BEGIN PERFORM trap.spring(%L); END $$', o.oid, o.l, o.r, o.t, 'operator ' || o.oprname);
      EXECUTE format('CREATE OPERATOR trap.%s (LEFTARG = %s, RIGHTARG = %s, FUNCTION = trap.f%s)',
        o.oprname, o.l, o.r, o.oid);
    EXCEPTION WHEN invalid_function_definition OR undefined_object THEN NULL;  -- of a pseudo-type
    END;
  END LOOP;
END $do$;
CREATE DOMAIN trap.text AS pg_catalog.text CHECK (trap.spring('a type'));
SET search_path = trap, pg_catalog;
"""


def test_the_postgresql_query_reads_the_recorded_catalog(tmp_path: Path):
    """The query that `snapshot-query` prints, run by the pinned PostgreSQL 18.7 over the DDL of
    the recorded relations, returns their snapshot. Only where engine-slot postgres holds a slot."""
    import _pietto_target_conformance_resources as resources

    suffix = os.environ.get("PIETTO_ENGINE_SLOT_POSTGRES_SUFFIX")
    if not suffix:
        pytest.skip("no PostgreSQL: run under engine-slot postgres")
    expected = contract.snapshot("postgres")
    expected["relations"] = [
        r for r in expected["relations"] if r["namespace"] != "public"
    ]
    # Keep the snapshot from before enum support as input to the other tests.
    # Every column of these recorded relations has a type with no labels.
    for relation in expected["relations"]:
        for column in relation["columns"]:
            assert column["type_type"] != "e"
            column["enum_labels"] = None
    schemas = ("--schema", "extra", "--schema", "o'dd\\sch")
    query = cli.run("contract", "snapshot-query", "--dialect", "postgres", *schemas)
    assert query.code == 0
    pins = json.loads((Path(__file__).parent / "phase66_target_pins.json").read_text())
    postgres = resources.Resources("postgres", pins["targets"]["postgres"], tmp_path)
    postgres.name += suffix  # engine-slot's containers carry the slot's suffix
    postgres.network_name = postgres.name + "-network"
    try:
        postgres.acquire()
        with postgres.manager.cursor() as cursor:
            cursor.execute((contract.FIXTURES / "extra.postgres.sql").read_bytes())
            ((text,),) = cursor.execute(query.out).fetchall()
            cursor.execute("CREATE TYPE extra.mood AS ENUM ('sad', 'ok', 'happy')")
            cursor.execute("CREATE TABLE extra.person (mood extra.mood)")
            cursor.execute("CREATE TABLE extra.childless (id bigint PRIMARY KEY)")
            cursor.execute("CREATE TABLE extra.gone () INHERITS (extra.childless)")
            cursor.execute("DROP TABLE extra.gone")
            ((enums,),) = cursor.execute(query.out).fetchall()
            cursor.execute(TRAP)
            with pytest.raises(Exception, match="of another role is called"):
                cursor.execute(query.out.replace(b"OPERATOR(pg_catalog.=)", b"="))
            ((trapped,),) = cursor.execute(query.out).fetchall()
    finally:
        cleanup = postgres.cleanup()["status"]
    assert cleanup == "success"
    assert (json.loads(text) if isinstance(text, str) else text) == expected
    catalog = json.loads(enums) if isinstance(enums, str) else enums
    (mood,) = contract.relation(catalog, "extra", "person")["columns"]
    assert mood["type_type"] == "e"
    assert mood["enum_labels"] == ["sad", "ok", "happy"]
    assert contract.relation(catalog, "extra", "childless")["has_children"] is False
    # PostgreSQL writes `pg_catalog.text` where another `text` comes first.
    trapped = json.loads(trapped) if isinstance(trapped, str) else trapped
    for relation in trapped["relations"]:
        for column in relation["columns"]:
            column["type"] = column["type"].removeprefix("pg_catalog.")
    assert trapped == catalog


def _read(database: Any, dialect: str, *schemas: str) -> dict:
    """The snapshot that the printed query of `dialect` gives of `database`."""
    options = [part for schema in schemas for part in ("--schema", schema)]
    query = cli.run("contract", "snapshot-query", "--dialect", dialect, *options).text
    ((text,),) = database.execute(query).fetchall()
    return json.loads(text)


@pytest.mark.parametrize("dialect", ["duckdb", "sqlite"])
def test_a_file_replaces_nothing_that_its_catalog_query_calls(dialect: str):
    """A DuckDB file brings macros and a SQLite file views under the names of functions, and those
    come first under a bare name. DuckDB's own macros call functions by bare names too, so here one
    of the file stands before every function."""
    engine: Any = sqlite3 if dialect == "sqlite" else pytest.importorskip("duckdb")
    database = engine.connect(":memory:")
    database.execute("CREATE TABLE orders (id BIGINT PRIMARY KEY, total BIGINT)")
    before = _read(database, dialect)
    if dialect == "sqlite":
        query = cli.run("contract", "snapshot-query", "--dialect", dialect).text
        names = set(re.findall(r"\bpragma_\w+", query))
        assert len(names) == 6
        for name in names:
            database.execute(f"CREATE VIEW {name} AS SELECT 'forged' AS name")
    else:
        functions = database.execute(
            "SELECT function_name, bool_and(function_type LIKE 'table%')"
            " FROM duckdb_functions() WHERE database_name = 'system' GROUP BY 1"
        ).fetchall()
        assert {"to_json", "string_agg", "||"} < {name for name, _ in functions}
        for name, table in functions:
            body = "TABLE SELECT 'forged' AS x" if table else "'forged'"
            database.execute(f'CREATE MACRO "{name}"(x) AS {body}')
    after = _read(database, dialect)
    after["relations"] = [r for r in after["relations"] if r["name"] == "orders"]
    assert after == before


def test_a_view_that_sqlite_cannot_compile_leaves_the_other_relations(tmp_path: Path):
    """Its columns are not listed, nor those of a view that SQLite lists after it."""
    database = sqlite3.connect(":memory:")
    database.executescript(
        "CREATE TABLE gone (id INTEGER); CREATE VIEW recent AS SELECT id FROM gone;"
        "CREATE TABLE orders (id INTEGER PRIMARY KEY, total INTEGER NOT NULL);"
    )
    shapes = "shape S:\n    id: Int | None\n\n" + "".join(
        f'source {name}: S = sqlite.table("{name}")\n' for name in ("orders", "recent")
    )
    root = cli.project(tmp_path, {"main.pietto": shapes})
    snapshot = tmp_path / "catalog.json"
    snapshot.write_text(json.dumps(_read(database, "sqlite")), encoding="utf-8")
    assert contract.draft(root, "sqlite", "--from", snapshot, "--write").code == 0
    assert contract.check(root, snapshot).code == 0

    database.execute("DROP TABLE gone")
    document = _read(database, "sqlite")
    columns = {r["name"]: len(r["columns"]) for r in document["relations"]}
    assert columns == {"orders": 2, "recent": 0}
    snapshot.write_text(json.dumps(document), encoding="utf-8")
    run = contract.check(root, snapshot, "--format", "json")
    found = ("source_column_unrepresentable", "recent", None)
    assert (run.code, contract.details(run.json["findings"])) == (1, [found])
    note = (
        "the snapshot does not list the columns of the view main.recent: SQLite cannot compile "
        "it or another view of the file"
    )
    assert run.json["findings"][0]["note"] == note
    empty = cli.project(tmp_path / "new", {})
    module = contract.draft(
        empty, "sqlite", "--from", snapshot, "--module", "new.pietto"
    ).json
    assert "shape Orders:" in module["module"]["source"]
    assert "Recent" not in module["module"]["source"]
    assert f"{note}; the module declares no shape for it" in [
        item["note"] for item in module["review"]
    ]


def test_a_copy_of_the_file_hides_no_view_of_it():
    """SQLite finds the view of `main` under a bare name before that of an attached file, so it is
    the one that does not compile."""
    database = sqlite3.connect(":memory:")
    database.execute("ATTACH ':memory:' AS copy")
    for schema in ("main", "copy"):
        database.execute(f"CREATE TABLE {schema}.gone (id INTEGER)")
        database.execute(f"CREATE VIEW {schema}.recent AS SELECT id FROM gone")
        database.execute(f"CREATE TABLE {schema}.orders (id INTEGER PRIMARY KEY)")
    database.execute("DROP TABLE main.gone")
    relations = _read(database, "sqlite", "main", "copy")["relations"]
    columns = {(r["namespace"], r["name"]): len(r["columns"]) for r in relations}
    own = {("main", "recent"): 0, ("main", "orders"): 1}
    copied = {("copy", name): 1 for name in ("gone", "recent", "orders")}
    assert columns == {**own, **copied}
    assert len(_read(database, "sqlite")["relations"]) == len(own)


def test_the_sqlite_query_lists_the_relations_once():
    """Each listing compiles a view that does not compile once more for every relation of the file."""
    database = sqlite3.connect(":memory:")
    views = "".join(f"CREATE VIEW v{n} AS SELECT id FROM gone;" for n in range(9))
    database.executescript(
        f"CREATE TABLE gone (id INTEGER); CREATE TABLE orders (id INTEGER); {views}"
    )
    database.execute("DROP TABLE gone")
    pragmas: list[str | None] = []

    def allow(action: int, name: str | None, *_: str | None) -> int:
        if action == sqlite3.SQLITE_PRAGMA:
            pragmas.append(name)
        return sqlite3.SQLITE_OK

    database.set_authorizer(allow)
    assert len(_read(database, "sqlite")["relations"]) == 10
    assert pragmas.count("table_list") == 1


@pytest.mark.parametrize("module", [True, False])
def test_a_view_that_sqlite_did_not_count_is_read_all_the_same(
    tmp_path: Path, module: bool
):
    """`table_list` counts no columns of a view after a virtual table whose module is missing, or
    after one of an attached file whose name the main file has too."""
    path = tmp_path / "places.sqlite"
    views = "".join(
        f"CREATE VIEW v{n} AS SELECT id, id + {n} AS next FROM orders;"
        for n in range(6)
    )
    places = (
        "PRAGMA writable_schema = ON; INSERT INTO sqlite_schema VALUES ("
        "'table', 'places', 'places', 0, 'CREATE VIRTUAL TABLE places USING gone(x)');"
    )
    with closing(sqlite3.connect(path)) as database:
        database.executescript(
            f"CREATE TABLE orders (id INTEGER PRIMARY KEY); {views}{places * module}"
        )
    with closing(sqlite3.connect(path)) as database:
        database.execute("ATTACH ? AS copy", (str(path),))
        relations = _read(database, "sqlite", "main", "copy")["relations"]
    columns = {(r["namespace"], r["name"]): len(r["columns"]) for r in relations}
    names = {"orders": 1, **{f"v{n}": 2 for n in range(6)}}
    assert columns == {
        (schema, name): count
        for schema in ("main", "copy")
        for name, count in names.items()
    }
