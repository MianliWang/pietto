"""`pietto contract draft --from` files that are no catalog snapshot: the schema dumps that
pg_dump 18.6, mysqldump 8.4.12, DuckDB 2.0.1's export and sqlite3's `.schema` wrote of the
snapshots' databases, the artifacts of dbt Core 1.12.8, and Arrow IPC and Parquet files."""

import json
from pathlib import Path

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract

# How a query names a TPC-H table, and one that reads columns that no storage describes.
READ = {
    # extra.book references a partitioned table.
    "postgres": (
        "public.{}",
        "SELECT id, t, d, p, v, i2, n FROM extra.edge; SELECT * FROM extra.book;"
        " SELECT * FROM extra.shelf; SELECT * FROM extra.shelf_low;"
        " SELECT * FROM extra.shelf_high",
    ),
    "mysql": ("tpch.{}", "SELECT * FROM extra.edge"),
    "duckdb": ("{}", "SELECT * FROM extra.edge"),
    "sqlite": ("{}", "SELECT * FROM edge"),
}
TABLES = "customer lineitem nation orders part partsupp region supplier".split()


def everything(directory: Path, dialect: str) -> Path:
    """The queries of each table that the comparison drafts."""
    name, edge = READ[dialect]
    tables = [f"SELECT * FROM {name.format(table)};\n" for table in TABLES]
    return written(directory, "".join([*tables, edge]), "all.sql")


def empty(directory: Path) -> Path:
    """A project without a source."""
    return cli.project(directory, {"main.pietto": "shape Unused:\n    a: Int\n"})


def drafted(root: Path, dialect: str, *options: str | Path) -> dict:
    """The draft of a new module, which must be written."""
    run = contract.draft(root, dialect, *options, "--module", "new.pietto")
    assert run.code == 0, run.json["errors"]
    return run.json


def refused(root: Path, dialect: str, *options: str | Path) -> tuple[str, str]:
    """The kind and message of the one error."""
    run = contract.draft(root, dialect, *options)
    (error,) = run.json["errors"]
    assert (run.code, run.json["contract"]) == (2, None)
    return error["kind"], error["message"]


def written(directory: Path, text: str | bytes, name: str = "dump.sql") -> Path:
    path = directory / name
    path.write_bytes(text.encode() if isinstance(text, str) else text)
    return path


def notes(document: dict, detail: str) -> list[str]:
    return [i["note"] for i in document["review"] if i["detail"] == detail]


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_a_dump_drafts_what_the_snapshot_of_its_database_does(
    tmp_path: Path, dialect: str
):
    root = empty(tmp_path / "project")
    queries = everything(tmp_path, dialect)
    snapshot, dump = (
        drafted(root, dialect, "--from", file, "--queries", queries)
        for file in (
            contract.FIXTURES / f"snapshot.{dialect}.json",
            contract.FIXTURES / f"dump.{dialect}.sql",
        )
    )
    assert "shape Lineitem:\n" in dump["module"]["source"]
    assert (dump["module"], dump["contract"]) == (
        snapshot["module"],
        snapshot["contract"],
    )
    # The review differs in what a dump does not state: the statements that it is not read
    # from, the database's default collation and the rows that a dump of some tables leaves out.
    same = [
        [i for i in d["review"] if i["detail"] != "ddl_statement_not_admitted"]
        for d in (dump, snapshot)
    ]
    known = {json.dumps(i) for i in same[1]}
    extra = [i for i in same[0] if json.dumps(i) not in known]
    if dialect == "postgres":
        assert [(i["detail"], i["column"]) for i in extra] == [
            ("source_collation_mismatch", "d"),
            ("source_collation_mismatch", "v"),
            ("source_key_unproven", None),
        ]
        for item in extra[:2]:
            assert "default, which the input does not resolve" in item["note"]
        assert "leaves out, as pg_dump -t does" in extra[2]["note"]
    else:
        assert extra == []
    unread = notes(dump, "ddl_statement_not_admitted")
    assert (unread == []) == (dialect == "sqlite"), unread


def test_a_snapshot_completes_a_dump_and_must_agree_with_it(tmp_path: Path):
    root = contract.project(tmp_path / "project", "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    region = "CREATE TABLE region (r_regionkey bigint PRIMARY KEY{});"
    both = lambda text: ("--from", written(tmp_path, text), "--from", snapshot)  # noqa: E731

    def dropped(document: dict) -> None:
        for column in contract.relation(document, "public", "region")["columns"]:
            column["ordinal"] += 1

    # A dropped column leaves a gap in the catalog's ordinals, which a dump does not state.
    gap = contract.write_snapshot(tmp_path, "postgres", dropped, "gap.json")
    assert contract.draft(root, "postgres", "--from", gap, "--from", snapshot).code == 0
    # The dump does not state a view's columns, and the snapshot does.
    view = "CREATE VIEW extra.v_edge AS SELECT 1;"
    assert contract.draft(root, "postgres", *both(view)).code == 0
    kind, message = refused(root, "postgres", *both(region.format("")))
    assert kind == "draft_input_mismatch"
    assert message.endswith("describe public.region differently.")


def test_a_dump_beside_a_snapshot_of_another_database(tmp_path: Path):
    root = contract.project(tmp_path / "project", "postgres")
    snapshot = contract.write_snapshot(tmp_path, "postgres")
    text = "CREATE TABLE app.extra (id bigint, word text);"
    options = ("--from", written(tmp_path, text), "--from", snapshot)
    queries = written(tmp_path, "SELECT * FROM app.extra, region", "q.sql")
    for order in (options, options[2:] + options[:2]):
        run = drafted(root, "postgres", *order, "--queries", queries)
        # The snapshot's server has a default collation, and the dump's table is not in it.
        (note,) = [
            i["note"]
            for i in run["review"]
            if i["detail"] == "source_collation_mismatch" and i["column"] == "word"
        ]
        assert "the input does not state the column's collation" in note


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_a_dump_and_a_snapshot_of_one_database_agree(tmp_path: Path, dialect: str):
    root = empty(tmp_path / "project")
    files = [
        contract.FIXTURES / f"{name}"
        for name in (f"dump.{dialect}.sql", f"snapshot.{dialect}.json")
    ]
    options = ("--queries", everything(tmp_path, dialect))
    alone = drafted(root, dialect, "--from", files[1], *options)
    for first, second in (files, files[::-1]):
        run = drafted(root, dialect, "--from", first, "--from", second, *options)
        assert run["module"] == alone["module"]
        assert run["contract"] == alone["contract"]


def test_two_inputs_agree_when_a_draft_takes_the_same_of_them(tmp_path: Path):
    root = empty(tmp_path / "project")
    table = "CREATE TABLE a (id INTEGER PRIMARY KEY, x INTEGER, y INTEGER) STRICT;\n"
    keys = [f"CREATE UNIQUE INDEX {i} ON a ({c});\n" for i, c in ("zx", "by")]
    # SQLite's `.schema` lists indexes by name, and a snapshot the last one first.
    one = written(tmp_path, table + "".join(keys), "one.sql")
    two = written(tmp_path, table + "".join(reversed(keys)), "two.sql")
    drafted(root, "sqlite", "--from", one, "--from", two)
    two.write_text(table + keys[0] + keys[1].replace("(y)", "(id, y)"))
    kind, _ = refused(root, "sqlite", "--from", one, "--from", two)
    assert kind == "draft_input_mismatch"

    # A dump does not say the name of a foreign key that a partition has from its table.
    table = (
        "CREATE TABLE p (id bigint PRIMARY KEY); CREATE TABLE c (a bigint, b bigint,"
        " CONSTRAINT {} FOREIGN KEY (a) REFERENCES p, CONSTRAINT {} FOREIGN KEY (b) REFERENCES p);"
    )
    one.write_text(table.format("x", "y"))
    two.write_text(table.format("y", "x"))
    drafted(root, "postgres", "--from", one, "--from", two)
    two.write_text(table.format("x", "y").replace("KEY (b)", "KEY (a)"))
    kind, _ = refused(root, "postgres", "--from", one, "--from", two)
    assert kind == "draft_input_mismatch"

    # The catalog's precision and scale of `double(10,2)` change nothing that is drafted.
    def double(document: dict) -> None:
        region = contract.relation(document, "tpch", "region")
        document["relations"] = [region]
        for column in region["columns"]:
            if column["name"] == "r_name":
                column |= {"type": "double(10,2)", "data_type": "double", "scale": 2}
                column |= {"precision": 10, "max_characters": None, "collation": None}
                column["character_set"] = None

    snapshot = contract.write_snapshot(tmp_path, "mysql", double)
    ddl = (contract.FIXTURES / "dump.mysql.sql").read_text(encoding="utf-8")
    region = ddl[ddl.index("CREATE TABLE `region`") :].split(";", 1)[0]
    lines = [
        "  `r_name` double(10,2) NOT NULL," if "`r_name`" in line else line
        for line in region.splitlines()
    ]
    dump = written(tmp_path, "USE `tpch`;\n" + "\n".join(lines) + ";")
    run = drafted(root, "mysql", "--from", snapshot, "--from", dump)
    assert "r_name: Float" in run["module"]["source"]


def test_types_that_a_storage_describes_must_agree(tmp_path: Path):
    root = empty(tmp_path / "project")
    dump = "CREATE TABLE a (id bigint, w {});"
    one = written(tmp_path, dump.format("app.word"), "one.sql")
    two = written(tmp_path, dump.format('citext COLLATE "C"'), "two.sql")
    # No storage describes either type: the shape leaves the column out in both.
    drafted(root, "postgres", "--from", one, "--from", two)
    two.write_text(dump.format("text"))
    kind, _ = refused(root, "postgres", "--from", one, "--from", two)
    assert kind == "draft_input_mismatch"


POSTGRES_ODD = """
\\connect shop
SET search_path = app;
CREATE TABLE only_text (a text, "B c" bit varying(9) NOT NULL, d numeric(5,-2), e jsonb);
CREATE TABLE parent (id bigint NOT NULL, n integer CONSTRAINT nn NOT NULL NO INHERIT);
CREATE TABLE child (extra text) INHERITS (parent);
CREATE TABLE late (id bigint, v smallint);
ALTER TABLE ONLY late ADD CONSTRAINT late_nn NOT NULL id NOT VALID;
CREATE UNIQUE INDEX late_v ON late USING btree (v) WHERE (v > 0);
CREATE TABLE changed (id bigint);
ALTER TABLE changed DROP COLUMN id;
CREATE FUNCTION f() RETURNS int LANGUAGE sql AS $$ SELECT 1; CREATE TABLE no (a int); $$;
INSERT INTO late VALUES (1, 'CREATE TABLE x (a int);');
COPY late (id, v) FROM stdin;
CREATE TABLE y (a int);
\\.
"""


def test_a_key_of_a_drafted_shape_takes_a_name_of_its_own(tmp_path: Path):
    root = empty(tmp_path / "project")
    # MySQL names a key after its first column.
    dump = """CREATE DATABASE shop; USE shop;
CREATE TABLE t (id bigint PRIMARY KEY, email bigint NOT NULL UNIQUE, a bigint NOT NULL,
  t_key bigint, UNIQUE KEY `a b` (a, email), UNIQUE KEY `group` (a));"""
    run = drafted(root, "mysql", "--from", written(tmp_path, dump), "--write")
    keys = [
        line.strip()
        for line in run["module"]["source"].splitlines()
        if "unique(" in line
    ]
    assert keys == [
        "id_key = unique(id)",
        "a_email_key = unique(a, email)",
        "email_key = unique(email)",
        "a_key = unique(a)",
    ]
    check = cli.run("check", "--project", root, "--format", "json")
    assert check.code == 0, check.json


def test_the_columns_a_shape_leaves_out_are_one_item_per_type(tmp_path: Path):
    root = empty(tmp_path / "project")
    dump = "CREATE TABLE t (id bigint, a inet, b inet, c inet, d money);"
    run = drafted(root, "postgres", "--from", written(tmp_path, dump))
    left = [i for i in run["review"] if i["detail"] == "source_column_unrepresentable"]
    assert [(i["column"], i["related"], i["note"]) for i in left] == [
        (
            None,
            ["a", "b", "c"],
            "no postgres storage describes inet; the shape leaves out the related columns",
        ),
        ("d", [], "no postgres storage describes money; the shape leaves it out"),
    ]


def test_relations_that_do_not_fit_one_module_are_refused(tmp_path: Path):
    root = empty(tmp_path / "project")
    columns = ", ".join(f"c{n} bigint" for n in range(1000))
    dump = written(
        tmp_path, "".join(f"CREATE TABLE t{n} ({columns});\n" for n in range(60))
    )
    kind, message = refused(
        root, "postgres", "--from", dump, "--module", "new.pietto", "--write"
    )
    assert kind == "draft_input_not_admitted"
    assert message.startswith("60 relations do not fit in the module new.pietto: ")
    assert "Limit it with --queries" in message
    assert not (root / "new.pietto").exists()
    queries = written(tmp_path, "SELECT c1 FROM t1", "q.sql")
    drafted(root, "postgres", "--from", dump, "--queries", queries)


def test_a_dump_is_read_as_the_server_reads_it(tmp_path: Path):
    root = empty(tmp_path / "project")
    names = ("only_text", "parent", "late")
    queries = written(tmp_path, "".join(f"SELECT * FROM {n};" for n in names), "q.sql")
    dump = written(tmp_path, POSTGRES_ODD)
    run = drafted(root, "postgres", "--from", dump, "--queries", queries)
    source = run["module"]["source"]
    assert "    a: Text | None\n    e: Json | None\n" in source
    # A NOT NULL that children do not inherit, one that is not valid, a partial index.
    assert "    id: Int\n    n: Int | None\n" in source
    assert "    id: Int | None\n    v: Int | None\n" in source
    assert notes(run, "source_column_unrepresentable") == [
        "no postgres storage describes bit varying(9); the shape leaves it out",
        "no postgres storage describes numeric(5,-2); the shape leaves it out",
    ]
    assert "late_v is partial; the shape leaves it out" in notes(
        run, "source_key_unproven"
    )
    unread = notes(run, "ddl_statement_not_admitted")
    assert [note.split(":")[0] for note in unread] == [
        "ALTER TABLE ... DROP",
        "COPY",
        "CREATE FUNCTION",
        "INSERT",
    ]
    # The tables whose columns the dump does not state are named, not guessed.
    queries.write_text("SELECT * FROM child; SELECT * FROM changed;")
    run = drafted(root, "postgres", "--from", dump, "--queries", queries)
    assert run["contract"]["sources"] == []
    changed, child = notes(run, "source_column_unrepresentable")
    assert "inherits" in child.lower() and "line 11" in changed


def test_a_dump_places_each_table_by_its_search_path(tmp_path: Path):
    dump = """SET search_path = app; CREATE TABLE a (id bigint);
RESET search_path; CREATE TABLE b (id bigint);
SET search_path = app; SET search_path TO DEFAULT; CREATE TABLE c (id bigint);
SET search_path = app; RESET ALL; CREATE TABLE d (id bigint);"""
    run = drafted(
        empty(tmp_path / "project"), "postgres", "--from", written(tmp_path, dump)
    )
    found = [source["relation"] for source in run["contract"]["sources"]]
    assert [(r["namespace"], r["name"]) for r in found] == [
        ("app", "a"),
        ("public", "b"),
        ("public", "c"),
        ("public", "d"),
    ]


def test_duckdb_places_each_table_by_its_schema_setting(tmp_path: Path):
    settings = [
        "SET schema = 'app'",
        "RESET schema",
        "SET search_path = 'app,main'",
        "RESET search_path",
        "SET SESSION schema TO app",
        "SET search_path = ''",
        "SET SCHEMA 'memory.app'",
        "SET schema = DEFAULT",
        "SET threads = 1",
        "SET schema = app; DROP TABLE gone",
    ]
    dump = "CREATE SCHEMA app;\nCREATE TABLE gone (id BIGINT);\n" + "".join(
        f"{setting};\nCREATE TABLE t{n} (id BIGINT);\n"
        for n, setting in enumerate(settings)
    )
    queries = "".join(
        f"SELECT id FROM {('main', 'app')['app' in setting]}.t{n};\n"
        for n, setting in enumerate(settings)
    )
    queries += "SELECT id FROM gone;\n"
    options = ("--from", written(tmp_path, dump))
    options += ("--queries", written(tmp_path, queries, "q.sql"))
    run = drafted(empty(tmp_path / "project"), "duckdb", *options)
    # The table of `main` is found from `app` too.
    assert ["gone" in note for note in notes(run, "source_relation_missing")] == [True]
    assert run["module"]["source"].count("\nshape T") == len(settings)


def test_mysql_character_set_words_choose_the_collation(tmp_path: Path):
    dump = """CREATE DATABASE shop; USE shop;
CREATE TABLE t (id bigint, a varchar(9) BINARY, b varchar(9) CHARACTER SET utf8mb4 BINARY,
  c varchar(9) ASCII, d varchar(9) UNICODE, e varchar(9) COLLATE utf8mb4_0900_bin
) DEFAULT CHARSET=utf8mb4;"""
    run = drafted(
        empty(tmp_path / "project"), "mysql", "--from", written(tmp_path, dump)
    )
    collations = [
        (i["column"], i["note"].split(";")[0])
        for i in run["review"]
        if i["detail"] == "source_collation_mismatch"
    ]
    assert collations == [
        ("a", "the column's collation is utf8mb4_bin"),
        ("b", "the column's collation is utf8mb4_bin"),
    ]
    # latin1 and ucs2 have no storage.
    (left,) = [
        i for i in run["review"] if i["detail"] == "source_column_unrepresentable"
    ]
    assert left["related"] == ["c", "d"]


def test_other_targets_dumps_keep_their_rules(tmp_path: Path):
    root = empty(tmp_path / "project")
    mysql = """
/*!40101 SET NAMES utf8mb4 */;
USE `shop`;
CREATE TABLE p (id bigint NOT NULL, PRIMARY KEY (id)) ENGINE=InnoDB;
CREATE TABLE c (
  id int(11) NOT NULL REFERENCES p (id),
  t varchar(9) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_bin NOT NULL,
  u int unsigned,
  UNIQUE KEY pre (t(3)),
  CONSTRAINT made FOREIGN KEY (id) REFERENCES p (id)
) ENGINE=InnoDB;
DELIMITER //
CREATE TRIGGER r BEFORE INSERT ON c FOR EACH ROW BEGIN SET NEW.u = 1; END//
DELIMITER ;
CREATE TABLE m (id bigint NOT NULL, FOREIGN KEY (id) REFERENCES p (id)) ENGINE=MyISAM;
"""
    run = drafted(root, "mysql", "--from", written(tmp_path, mysql))
    source = run["module"]["source"]
    # MySQL ignores a column's REFERENCES, and MyISAM every foreign key.
    assert source.count("relationship ") == 2 and "relationship CP" in source
    assert "    id: Int\n    t: Text\n    p_key" not in source
    assert "pre is a prefix; the shape leaves it out" in notes(
        run, "source_key_unproven"
    )
    kind, message = refused(
        root, "mysql", "--from", written(tmp_path, "CREATE TABLE a (b int);")
    )
    assert kind == "draft_input_not_admitted" and "--databases" in message

    sqlite = """CREATE TABLE a (id INTEGER PRIMARY KEY, n TEXT NOT NULL, UNIQUE (n)) STRICT;
CREATE TABLE d (id INTEGER PRIMARY KEY DESC, k TEXT PRIMARY KEY);
"""
    kind, message = refused(root, "sqlite", "--from", written(tmp_path, sqlite))
    assert kind == "draft_input_not_admitted" and "second primary key" in message
    alias = sqlite.splitlines()[0] + "CREATE TABLE loose (id INTEGER PRIMARY KEY);"
    run = drafted(root, "sqlite", "--from", written(tmp_path, alias))
    assert (
        "    id: Int\n    n: Text\n    a_key = unique(id)\n"
        in (run["module"]["source"])
    )
    assert "Loose" not in run["module"]["source"]


@pytest.mark.parametrize(
    ("text", "kind", "message"),
    [
        (b"\xff\xfe", "draft_input_not_admitted", "The schema dump is not UTF-8 text."),
        ("-- nothing\n", "draft_input_not_admitted", "as postgres SQL it creates no"),
        ("CREATE TABLE a (b int", "draft_input_not_admitted", "at line 1: "),
        ("CREATE TABLE a (b int);\n" * 2, "draft_input_not_admitted", "created twice"),
        ("SELECT 'a", "draft_input_not_admitted", "at line 1: "),
        ("(" * 300_000, "draft_input_not_admitted", ""),
        (
            "CREATE TABLE a (" + ", ".join(f"c{n} int" for n in range(4097)) + ");",
            "draft_input_not_admitted",
            "",
        ),
        (
            "\\connect one\nCREATE TABLE a (b int);\n\\connect two\nCREATE TABLE a (b int);",
            "draft_input_not_admitted",
            "names a second database",
        ),
        (
            "".join(
                f"CREATE TABLE t{n} ({', '.join(f'c{c} int' for c in range(500))});"
                for n in range(1001)
            ),
            "draft_input_not_admitted",
            "more than 10000 relations or 500000 columns",
        ),
        (
            "CREATE TABLE a (b int) PARTITION BY LIST (b);"
            + "ALTER TABLE a ADD UNIQUE (b);" * 1000
            + "".join(
                f"CREATE TABLE p{n} PARTITION OF a FOR VALUES IN ({n});"
                for n in range(101)
            ),
            "draft_input_not_admitted",
            "partitions take more than 100000 keys",
        ),
        ("-" * (16 * 1024 * 1024 + 1), "snapshot_limit_exceeded", "--schema-only"),
    ],
    ids="bytes empty open twice quote deep wide databases columns keys large".split(),
)
def test_a_file_that_is_no_dump_is_refused(
    tmp_path: Path, text: str | bytes, kind: str, message: str
):
    root = empty(tmp_path / "project")
    found = refused(root, "postgres", "--from", written(tmp_path, text))
    assert found[0] == kind and message in found[1], found


DBT_MODULE = """
shape Orders:
    id: Int
    customer_id: Int
    total: Decimal(12, 2) | None
    placed: Timestamp | None
    note: Text | None

shape Customers:
    id: Int
    name: Text | None
    joined: Date | None
    country: Text | None
    customers_id_key = unique(id)
"""


def dbt(directory: Path, *changes: tuple[str, str, str]) -> list[str | Path]:
    """The options of the two artifacts, with (file, old, new) replaced in one."""
    options: list[str | Path] = []
    for kind in ("catalog", "manifest"):
        text = (contract.FIXTURES / f"dbt.{kind}.json").read_text(encoding="utf-8")
        for file, old, new in changes:
            if file == kind:
                assert old in text
                text = text.replace(old, new)
        options += ["--from", written(directory, text, f"{kind}.json")]
    return options


def shapes(source: str) -> set[str]:
    parts = source.strip().split("\n\n")
    return {part for part in parts if part.startswith("shape ")}


def test_dbt_artifacts_draft_types_and_the_tests_as_promises(tmp_path: Path):
    root = empty(tmp_path / "project")
    queries = written(
        tmp_path, "SELECT * FROM orders; SELECT * FROM customers", "q.sql"
    )
    run = drafted(root, "duckdb", *dbt(tmp_path), "--queries", queries)
    source = run["module"]["source"]
    assert shapes(source) == shapes(DBT_MODULE)
    assert (
        "relationship OrdersCustomers(child: Orders, parent: Customers): "
        "child.customer_id == parent.id\n"
    ) in source
    promises = {
        (i["relation"]["name"], i["column"], i["note"].split(":")[0])
        for i in run["review"]
        if "the dbt test" in i["note"]
    }
    assert promises == {
        ("customers", "id", "not_null is a promise"),
        ("customers", "id", "unique is a promise"),
        ("orders", "id", "not_null is a promise"),
        ("orders", "customer_id", "not_null is a promise"),
    }
    # A severity of warn, a where, an error_if, an expression and accepted_values prove nothing.
    (unread,) = [n for n in notes(run, "premise_unproven") if "dbt tests are not" in n]
    assert unread.startswith("5 dbt tests are not read as a promise, the first ")
    (relationship,) = notes(run, "relationship_unproven")
    assert "a dbt test, which the database does not enforce" in relationship
    (nulls,) = notes(run, "source_null_unproven")
    assert nulls.startswith("a dbt catalog states no constraint")


def test_dbt_relations_that_the_catalog_does_not_list_are_named(tmp_path: Path):
    root = empty(tmp_path / "project")
    options = dbt(tmp_path)
    path = tmp_path / "catalog.json"
    assert options[1] == path
    catalog = json.loads(path.read_text(encoding="utf-8"))
    del catalog["nodes"]["model.shop.customers"]
    path.write_text(json.dumps(catalog), encoding="utf-8")
    run = drafted(root, "duckdb", *options)
    assert "shape Customers" not in run["module"]["source"]
    (missing,) = notes(run, "source_relation_missing")
    assert missing.startswith(
        "the dbt catalog lists no relation for 1 of the manifest's models"
    )
    assert "the first model.shop.customers; nothing is drafted" in missing
    (lost,) = [n for n in notes(run, "premise_unproven") if "does not list" in n]
    assert "dbt tests are of a relation" in lost


def test_a_project_test_that_replaces_dbts_is_no_promise(tmp_path: Path):
    root = empty(tmp_path / "project")
    queries = written(tmp_path, "SELECT * FROM customers", "q.sql")
    own = ("manifest", "macro.dbt.test_not_null", "macro.shop.test_not_null")
    run = drafted(root, "duckdb", *dbt(tmp_path, own), "--queries", queries)
    assert "    id: Int | None\n" in run["module"]["source"]


@pytest.mark.parametrize(
    ("dialect", "changes", "message"),
    [
        ("sqlite", [], "whether a SQLite table is STRICT"),
        ("postgres", [], "of the duckdb adapter; --dialect is postgres."),
        ("duckdb", [("manifest", "1.12.8", "1.11.0")], "is not of dbt Core 1.12.8"),
        ("duckdb", [("manifest", "/v12.json", "/v11.json")], "manifest v12"),
        ("duckdb", [("catalog", '"errors":null', '"errors":["x"]')], "reports errors"),
        ("duckdb", [("catalog", "model.shop.orders", "model.shop.o")], "one `dbt docs"),
        ("duckdb", [("catalog", '"index":2', '"index":1')], "lists a column twice"),
        ("duckdb", [("catalog", "/dbt/catalog/v1", "/dbt/run-results/v6")], "does not"),
    ],
    ids="sqlite adapter release schema errors project columns kind".split(),
)
def test_other_dbt_artifacts_are_refused(
    tmp_path: Path, dialect: str, changes: list, message: str
):
    root = empty(tmp_path / "project")
    kind, text = refused(root, dialect, *dbt(tmp_path, *changes))
    assert kind == "draft_input_not_admitted" and message in text, text


def test_one_dbt_artifact_alone_is_refused(tmp_path: Path):
    root = empty(tmp_path / "project")
    options = dbt(tmp_path)
    for chosen in (options[:2], options[2:]):
        kind, text = refused(root, "duckdb", *chosen)
        assert kind == "draft_input_not_admitted" and "together" in text
    kind, text = refused(root, "duckdb", *options, *options[:2])
    assert kind == "draft_input_not_admitted" and "second dbt artifact" in text


COLUMNS = """shape Orders:
    id: Int
    name: Text | None
    total: Decimal(12, 2) | None
    placed: Timestamp | None
    day: Date | None
    rate: Float | None
    data: Bytes | None
    ok: Bool | None"""


def arrow_schema():
    pa = pytest.importorskip("pyarrow", reason="it writes the Arrow files")
    return pa, pa.schema(
        [
            pa.field("id", pa.int64(), nullable=False),
            ("name", pa.string()),
            ("total", pa.decimal128(12, 2)),
            ("placed", pa.timestamp("us")),
            ("day", pa.date32()),
            ("rate", pa.float64()),
            ("data", pa.binary()),
            ("ok", pa.bool_()),
            ("small", pa.int8()),
            ("large", pa.large_string()),
            ("coded", pa.dictionary(pa.int32(), pa.string())),
            ("zoned", pa.timestamp("us", tz="UTC")),
            ("nested", pa.list_(pa.struct([("x", pa.int64())]))),
        ]
    )


@pytest.mark.parametrize("name", ["orders.arrow", "orders.arrows"])
def test_an_arrow_file_or_stream_drafts_its_schema(tmp_path: Path, name: str):
    pa, schema = arrow_schema()
    path = tmp_path / name
    make = pa.ipc.new_file if name.endswith("w") else pa.ipc.new_stream
    with make(path, schema):
        pass
    root = empty(tmp_path / "project")
    run = drafted(root, "duckdb", "--from", path)
    assert shapes(run["module"]["source"]) == {COLUMNS}
    assert 'source orders: Orders = duckdb.arrow("orders")\n' in run["module"]["source"]
    left = notes(run, "source_column_unrepresentable")
    assert [note.split(";")[0].split("describes ")[1] for note in left] == [
        "arrow integer of another width",
        "arrow LargeUtf8",
        "arrow dictionary",
        "arrow timestamp with another unit or a time zone",
        "arrow List",
    ]
    assert any("are those of the file" in n for n in notes(run, "premise_unproven"))
    assert notes(run, "source_key_unproven") == ["a columnar file states no key"]

    kind, text = refused(root, "postgres", "--from", path)
    assert kind == "draft_input_not_admitted"
    assert text == (
        "An Arrow or Parquet file drafts a contract for duckdb; --dialect is postgres."
    )
    whole = path.read_bytes()
    for cut in (7, 40, len(whole) // 2):
        path.write_bytes(whole[:cut])
        if name.endswith("s") and cut > 40:
            path.write_bytes(whole[:8] + b"\0" * (len(whole) - 8))
        kind, text = refused(root, "duckdb", "--from", path)
        assert kind == "draft_input_not_admitted", (cut, text)
    # The metadata's length is bounded before anything of that size is read.
    path.write_bytes(b"\xff\xff\xff\xff\xff\xff\xff\x7f" + b"\0" * 64)
    assert "exceeds 1048576 bytes" in refused(root, "duckdb", "--from", path)[1]


def test_an_arrow_schema_that_names_a_column_twice_is_refused(tmp_path: Path):
    pa, _ = arrow_schema()
    path = tmp_path / "orders.arrow"
    root = empty(tmp_path / "project")
    for second in ("a", "A"):
        with pa.ipc.new_file(
            path, pa.schema([("a", pa.int64()), (second, pa.int64())])
        ):
            pass
        kind, text = refused(root, "duckdb", "--from", path)
        assert kind == "draft_input_not_admitted" and "names a column twice" in text


def test_a_parquet_file_drafts_what_duckdb_reads(tmp_path: Path):
    duckdb = pytest.importorskip("duckdb", reason="it writes the Parquet file")
    path = tmp_path / "it's" / "orders.parquet"
    path.parent.mkdir()
    # DuckDB writes REQUIRED for a column of the file that holds no NULL.
    duckdb.connect().execute(
        "COPY (SELECT 1::BIGINT AS id, NULL::VARCHAR AS name, NULL::DECIMAL(12, 2) AS total, "
        "NULL::TIMESTAMP AS placed, NULL::DATE AS day, NULL::DOUBLE AS rate, "
        "NULL::BLOB AS data, NULL::BOOLEAN AS ok, NULL::STRUCT(x BIGINT, y BIGINT[]) AS s, "
        "NULL::INTEGER AS i, NULL::JSON AS j) TO '"
        + str(path).replace("'", "''")
        + "' (FORMAT parquet)"
    )
    root = empty(tmp_path / "project")
    run = drafted(root, "duckdb", "--from", path)
    assert shapes(run["module"]["source"]) == {COLUMNS + "\n    j: Json | None"}
    left = notes(run, "source_column_unrepresentable")
    assert [note.split(";")[0].split("describes ")[1] for note in left] == [
        "STRUCT(x BIGINT, y BIGINT[])",
        "INTEGER",
    ]
    whole = path.read_bytes()
    for data, message in (
        (whole[:-8], "does not end as a Parquet file does"),
        (whole[:-8] + b"\xff\xff\xff\x7fPAR1", "does not end as a Parquet file does"),
        (
            b"PAR1" + b"\0" * (len(whole) - 12) + whole[-8:],
            "has no footer that DuckDB reads",
        ),
    ):
        path.write_bytes(data)
        kind, text = refused(root, "duckdb", "--from", path)
        assert kind == "draft_input_not_admitted" and message in text, text


def test_a_parquet_name_that_duckdb_takes_for_a_pattern(tmp_path: Path):
    duckdb = pytest.importorskip("duckdb", reason="it writes the Parquet files")
    root = empty(tmp_path / "project")
    path, other = tmp_path / "part[1].parquet", tmp_path / "part1.parquet"
    write = "COPY (SELECT 1::BIGINT AS {}) TO '{}' (FORMAT parquet)"
    duckdb.connect().execute(write.format("id", other)).execute(write.format("n", path))
    kind, text = refused(root, "duckdb", "--from", path)
    assert kind == "draft_input_not_admitted"
    assert text.endswith(
        "DuckDB takes *, ? and [ in its path for a pattern; rename it."
    )
