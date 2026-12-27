"""`pietto contract draft --from` files that are no catalog snapshot: the schema dumps that
pg_dump 18.6, mysqldump 8.4.12, DuckDB 2.0.1's export and sqlite3's `.schema` wrote of the
snapshots' databases, the artifacts of dbt Core 1.12.8, and Arrow IPC and Parquet files."""

from itertools import permutations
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
        "SELECT id, t, d, p, v, i2, n, nn FROM extra.edge; SELECT * FROM extra.book;"
        " SELECT * FROM extra.shelf; SELECT * FROM extra.shelf_low;"
        " SELECT * FROM extra.shelf_high",
    ),
    "mysql": ("tpch.{}", "SELECT * FROM extra.edge"),
    "duckdb": ("{}", "SELECT * FROM extra.edge"),
    "sqlite": ("{}", "SELECT * FROM edge"),
}
TABLES = "customer lineitem nation orders part partsupp region supplier".split()
NEGATIVE_SCALE_NOTE = (
    "a Decimal does not have the digits of numeric(5,-2): declare the field as "
    "Decimal(p, s) and draft again; the shape leaves it out"
)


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
    known = json.dumps(snapshot["contract"])
    if dialect == "postgres":
        # Both measured inputs declare extra.edge.nn as numeric(5,-2).
        for draft in (snapshot, dump):
            assert [
                (i["detail"], i["note"]) for i in draft["review"] if i["column"] == "nn"
            ] == [("source_column_unrepresentable", NEGATIVE_SCALE_NOTE)]
        # A dump does not state the database's default collation.
        assert known.count('"en_US.utf8"') == 2
        known = known.replace('"en_US.utf8"', '"C"')
    assert (dump["module"], dump["contract"]) == (
        snapshot["module"],
        json.loads(known),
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


@pytest.mark.parametrize(
    ("dialect", "setting", "other", "agrees"),
    [
        ("sqlite", None, "REGION", True),
        ("duckdb", None, "REGION", True),
        ("mysql", 1, "TPCH.REGION", True),
        ("mysql", 2, "TPCH.REGION", True),
        ("mysql", 0, "tpch.REGION", False),
        ("mysql", 0, "TPCH.region", False),
        ("mysql", 1, "other.region", False),
        ("postgres", None, '"REGION"', False),
        ("sqlite", None, "other", False),
    ],
)
def test_repeated_foreign_keys_use_the_parent_name_rules_of_all_inputs(
    tmp_path: Path, dialect: str, setting: int | None, other: str, agrees: bool
):
    namespace = {"postgres": "public", "mysql": "tpch"}.get(dialect, "main")

    def parent(document: dict) -> None:
        document["relations"] = [contract.relation(document, namespace, "region")]
        if setting is not None:
            document["server"]["lower_case_table_names"] = setting

    root = empty(tmp_path)
    snapshot = contract.write_snapshot(tmp_path, dialect, parent)
    prefix = "USE tpch; " if dialect == "mysql" else ""
    integer = "BIGINT" if dialect == "duckdb" else "INTEGER"
    ddl = (
        f"{prefix}CREATE TABLE item (code {integer}, "
        "FOREIGN KEY (code) REFERENCES {} (r_regionkey));"
    )
    one = written(tmp_path, ddl.format("region"), "one.sql")
    two = written(tmp_path, ddl.format(other), "two.sql")
    # Only the snapshot states the server's rules, even when it comes last.
    for files in permutations((snapshot, one, two)):
        options = [arg for file in files for arg in ("--from", file)]
        if agrees:
            run = drafted(root, dialect, *options)
            assert "child.code == parent.r_regionkey" in run["module"]["source"]
        else:
            first, last = [f for f in files if f != snapshot]
            kind, message = refused(root, dialect, *options)
            assert kind == "draft_input_mismatch"
            assert (
                message == f"{first} and {last} describe {namespace}.item differently."
            )


def test_duckdb_integer_foreign_key_has_no_storage(tmp_path: Path):
    def parent(document: dict) -> None:
        document["relations"] = [contract.relation(document, "main", "region")]

    root = empty(tmp_path)
    snapshot = contract.write_snapshot(tmp_path, "duckdb", parent)
    ddl = "CREATE TABLE item (code INTEGER, FOREIGN KEY (code) REFERENCES {} (r_regionkey));"
    one = written(tmp_path, ddl.format("region"), "one.sql")
    two = written(tmp_path, ddl.format("REGION"), "two.sql")
    for files in permutations((snapshot, one, two)):
        options = [arg for file in files for arg in ("--from", file)]
        run = drafted(root, "duckdb", *options)
        assert "relationship " not in run["module"]["source"]
        assert any(
            "no duckdb storage describes INTEGER" in note
            for note in notes(run, "source_column_unrepresentable")
        )


@pytest.mark.parametrize("dialect", contract.DIALECTS)
def test_server_settings_compare_by_name(tmp_path: Path, dialect: str):
    root = empty(tmp_path / "project")
    original = contract.FIXTURES / f"snapshot.{dialect}.json"
    document = contract.snapshot(dialect)
    document["server"] = dict(reversed(document["server"].items()))
    reordered = written(tmp_path, json.dumps(document), "reordered.json")
    single = drafted(root, dialect, "--from", original)
    for one, two in ((original, reordered), (reordered, original)):
        assert drafted(root, dialect, "--from", one, "--from", two) == single


def _postgres_text(
    tmp_path: Path, file: str, names: list[str], collation: str = "default"
) -> Path:
    def change(document: dict) -> None:
        table = contract.relation(document, "extra", "edge")
        column = next(c for c in table["columns"] if c["name"] == "d")
        column.update(ordinal=1, collation=collation, collation_names=names)
        table.update(
            columns=[column], constraints=[], unique_indexes=[], has_children=False
        )
        document["relations"] = [table]

    return contract.write_snapshot(tmp_path, "postgres", change, file)


@pytest.mark.parametrize(
    "names",
    [
        ["default"],
        ["en_US.utf8", "default"],
        ["en_US", "en_US.utf8", "default"],
        [],
    ],
)
def test_postgres_collation_names_must_agree(tmp_path: Path, names: list[str]):
    root = empty(tmp_path / "project")
    one = _postgres_text(tmp_path, "one.json", ["en_US.utf8", "en_US", "default"])
    two = _postgres_text(tmp_path, "two.json", names)
    dump = written(tmp_path, "CREATE TABLE extra.edge (d text);")
    for first, second in ((one, two), (two, one)):
        for files in ((first, second), (dump, first, second), (first, dump, second)):
            options = [arg for file in files for arg in ("--from", file)]
            assert refused(root, "postgres", *options) == (
                "draft_input_mismatch",
                f"{first} and {second} describe extra.edge differently.",
            )


def test_postgres_collation_names_can_be_empty(tmp_path: Path):
    root = empty(tmp_path / "project")
    # A nondeterministic collation has no name a contract can declare.
    snapshot = _postgres_text(tmp_path, "loose.json", [], "loose")
    dump = written(tmp_path, "CREATE TABLE extra.edge (d text COLLATE loose);")
    for first, second in ((snapshot, dump), (dump, snapshot)):
        assert refused(root, "postgres", "--from", first, "--from", second) == (
            "draft_input_mismatch",
            f"{first} and {second} describe extra.edge differently.",
        )


def test_postgres_collation_names_complete_a_dump(tmp_path: Path):
    one = _postgres_text(tmp_path, "one.json", ["en_US.utf8", "en_US", "default"])
    two = _postgres_text(tmp_path, "two.json", ["en_US.utf8", "default", "en_US"])
    dump = written(tmp_path, "CREATE TABLE extra.edge (d text);")
    for i, files in enumerate(((dump, one, two), (two, one, dump))):
        root = empty(tmp_path / str(i))
        options = [arg for file in files for arg in ("--from", file)]
        run = drafted(root, "postgres", *options, "--write")
        (field,) = run["contract"]["sources"][0]["fields"]
        assert field["representation"]["domain"]["collation"] == "en_US.utf8"
        for snapshot in (one, two):
            assert contract.check(root, snapshot).code == 0


@pytest.mark.parametrize(
    ("left", "right", "relationship"),
    [
        ("INTEGER", "STRUCT(id BIGINT)", None),
        ("INTEGER", "INT32", True),
        ("STRUCT(id BIGINT)", "STRUCT(id INT64)", False),
        pytest.param("UUID", "uuid", True, id="uuid-case"),
        pytest.param("UuId", '"UUID"', True, id="quoted-uuid"),
        pytest.param("INTEGER", '"signed"', True, id="quoted-integer"),
        pytest.param("DECIMAL(9,2)", '"numeric"(9, 2)', True, id="quoted-decimal"),
        pytest.param("DECIMAL(9,2)[]", "dec(9,2)[]", False, id="decimal-list"),
        pytest.param("DECIMAL(9,2)[2]", "NUMERIC(9,2)[2]", False, id="decimal-array"),
        pytest.param("UUID", '"app"."UUID"', None, id="qualified-uuid"),
        pytest.param("INTEGER", '"int4"[]', None, id="integer-list"),
        pytest.param("pair", '"DOUBLE PRECISION"', False, id="quoted-phrase"),
        pytest.param("DECIMAL(9,2)", "NUMERIC(9,3)", None, id="different-scale"),
    ],
)
def test_duckdb_inputs_must_agree_on_column_fields(
    tmp_path: Path, left: str, right: str, relationship: bool | None
):
    root = empty(tmp_path / "project")
    ddl = (
        "CREATE TABLE customer (id BIGINT PRIMARY KEY);"
        " CREATE TABLE o (customer {}, a BIGINT);"
    )
    one = written(tmp_path, ddl.format(left), "one.sql")
    two = written(tmp_path, ddl.format(right), "two.sql")
    # The inner column customer can hide the outer table in customer.id.
    query = written(
        tmp_path,
        "SELECT 1 FROM customer WHERE EXISTS (SELECT 1 FROM o WHERE customer.id = o.a)",
        "query.sql",
    )
    for first, second in ((one, two), (two, one)):
        options = ("--from", first, "--from", second, "--queries", query)
        if relationship is None:
            assert refused(root, "duckdb", *options, "--module", "new.pietto") == (
                "draft_input_mismatch",
                f"{first} and {second} describe main.o differently.",
            )
        else:
            run = drafted(root, "duckdb", *options)
            assert ("child.a == parent.id" in run["module"]["source"]) is relationship


def test_duckdb_quoted_types_keep_their_storage(tmp_path: Path):
    root = empty(tmp_path / "project")
    one = written(
        tmp_path,
        "CREATE TABLE item (id BIGINT, n DECIMAL(9,2), u UUID, i INTEGER, j INTEGER, k INTEGER);",
        "one.sql",
    )
    two = written(
        tmp_path,
        'CREATE TABLE item (id "int8", n "dec"(9,2), u "uUiD", i "integer", j "int4", k "INT32");',
        "two.sql",
    )
    for first, second in ((one, two), (two, one)):
        run = drafted(root, "duckdb", "--from", first, "--from", second)
        (item,) = run["contract"]["sources"]
        assert [f["column"] for f in item["fields"]] == ["id", "n"]
        omitted = notes(run, "source_column_unrepresentable")
        assert any("no duckdb storage describes UUID" in note for note in omitted)
        assert any("no duckdb storage describes INTEGER" in note for note in omitted)


def test_duckdb_decimal_arrays_have_no_scalar_storage(tmp_path: Path):
    def arrays(document: dict) -> None:
        table = contract.relation(document, "extra", "edge")
        document["relations"] = [table]
        columns = {c["name"]: c for c in table["columns"]}
        # Even if the snapshot states precision and scale for the element.
        columns["n"]["type"] += "[]"
        columns["big"]["type"] += "[2]"
        table.update(columns=[columns[k] for k in ("id", "n", "big")], constraints=[])

    root = empty(tmp_path / "project")
    snapshot = contract.write_snapshot(tmp_path, "duckdb", arrays)
    run = drafted(root, "duckdb", "--from", snapshot)
    (edge,) = run["contract"]["sources"]
    assert [f["column"] for f in edge["fields"]] == ["id"]
    assert [
        i["column"]
        for i in run["review"]
        if i["detail"] == "source_column_unrepresentable"
    ] == ["n", "big"]


def test_mysql_column_visibility_must_agree(tmp_path: Path):
    root = empty(tmp_path / "project")
    query = written(tmp_path, "SELECT * FROM tpch.x", "q.sql")
    document = contract.snapshot("mysql")
    table = contract.relation(document, "tpch", "region")
    document["relations"] = [table]
    integer = next(c for c in table["columns"] if c["name"] == "r_regionkey")
    table.update(name="x", indexes=[])
    ddl = "USE tpch; CREATE TABLE x (id BIGINT NOT NULL, k BIGINT NOT NULL{});"
    files = {}
    for name, extra in (("visible", ""), ("hidden", "INVISIBLE")):
        table["columns"] = [
            dict(integer, name="id", ordinal=1),
            dict(integer, name="k", ordinal=2, extra=extra),
        ]
        flag = " /*!80023 INVISIBLE */" if extra else ""
        files[written(tmp_path, ddl.format(flag), f"{name}.sql")] = extra
        files[written(tmp_path, json.dumps(document), f"{name}.json")] = extra
    for one, two in permutations(files, 2):
        options = ("--from", one, "--from", two, "--queries", query)
        if files[one] != files[two]:
            assert refused(root, "mysql", *options, "--module", "new.pietto") == (
                "draft_input_mismatch",
                f"{one} and {two} describe tpch.x differently.",
            )
        else:
            run = drafted(root, "mysql", *options)
            (entry,) = run["contract"]["sources"]
            expected = ["id"] if files[one] else ["id", "k"]
            assert [f["column"] for f in entry["fields"]] == expected


def test_server_settings_reject_repeated_names_and_changed_types(tmp_path: Path):
    root = empty(tmp_path / "project")
    one = contract.write_snapshot(tmp_path, "postgres")
    document = contract.snapshot("postgres")
    server = document["server"] = dict(reversed(document["server"].items()))
    repeated = json.dumps(document).replace(
        '"server": {', '"server": {"datlocale": null, ', 1
    )
    two = written(tmp_path, repeated, "other.json")
    options = ("--from", one, "--from", two)
    assert refused(root, "postgres", *options)[0] == "snapshot_format_mismatch"
    server["version_num"] = str(server["version_num"])
    two.write_text(json.dumps(document), encoding="utf-8")
    assert refused(root, "postgres", *options) == (
        "draft_input_mismatch",
        f"{one} and {two} describe the server differently.",
    )


def test_a_server_mismatch_names_the_inputs_that_state_the_server(tmp_path: Path):
    def changed(document: dict) -> None:
        document["server"]["version"] = "3.49.0"

    root = empty(tmp_path)
    dump = written(tmp_path, "CREATE TABLE a (x INTEGER);")
    one = contract.write_snapshot(tmp_path, "sqlite")
    two = contract.write_snapshot(tmp_path, "sqlite", changed, "other.json")
    kind, message = refused(
        root, "sqlite", "--from", dump, "--from", one, "--from", two
    )
    assert kind == "draft_input_mismatch"
    assert message == f"{one} and {two} describe the server differently."


def test_a_mismatch_names_the_inputs_that_supply_the_columns(tmp_path: Path):
    root = empty(tmp_path)
    view = written(tmp_path, "CREATE VIEW a AS SELECT 1;", "view.sql")
    one = written(tmp_path, "CREATE TABLE a (x TEXT, y TEXT);", "one.sql")
    two = written(tmp_path, "CREATE TABLE a (x INTEGER, y TEXT);", "two.sql")
    kind, message = refused(
        root, "sqlite", "--from", view, "--from", one, "--from", two
    )
    assert kind == "draft_input_mismatch"
    assert message == f"{one} and {two} describe main.a differently."

    # A later dump can supply just one of the missing collations.
    x = written(tmp_path, "CREATE TABLE a (x TEXT COLLATE nocase, y TEXT);", "x.sql")
    y = written(tmp_path, "CREATE TABLE a (x TEXT, y TEXT COLLATE nocase);", "y.sql")
    two.write_text("CREATE TABLE a (x TEXT COLLATE rtrim, y TEXT);", encoding="utf-8")
    kind, message = refused(
        root, "sqlite", "--from", one, "--from", x, "--from", y, "--from", two
    )
    assert kind == "draft_input_mismatch"
    assert message == f"{x} and {two} describe main.a differently."


@pytest.mark.parametrize(
    ("one", "two", "agrees"),
    [
        ("DATE", "BOOLEAN", False),
        ("DATETIME", "DATE", False),
        ("TIMESTAMP", "NUMERIC", False),
        ("BLOB", "", False),
        ("BOOL", "BOOLEAN", True),
        ("DATETIME", "TIMESTAMP", True),
        ("NUMERIC", "DECIMAL(10,2)", True),
    ],
)
def test_sqlite_inputs_must_agree_on_the_new_shape(
    tmp_path: Path, one: str, two: str, agrees: bool
):
    root = empty(tmp_path / "project")
    ddl = "CREATE TABLE a (id INTEGER, k {});"
    left = written(tmp_path, ddl.format(one), "one.sql")
    right = written(tmp_path, ddl.format(two), "two.sql")
    expected = drafted(root, "sqlite", "--from", left) if agrees else None
    for first, second in ((left, right), (right, left)):
        options = ("--from", first, "--from", second)
        if agrees:
            assert expected is not None
            run = drafted(root, "sqlite", *options)
            assert run["module"] == expected["module"]
            assert run["contract"] == expected["contract"]
        else:
            assert refused(root, "sqlite", *options) == (
                "draft_input_mismatch",
                f"{first} and {second} describe main.a differently.",
            )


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


@pytest.mark.parametrize("limited", [False, True])
def test_open_numeric_inputs_must_agree_before_limiting_columns(
    tmp_path: Path, limited: bool
):
    def real(document: dict) -> None:
        columns = contract.relation(document, "extra", "edge")["columns"]
        nu = next(c for c in columns if c["name"] == "nu")
        nu |= {"type": "real", "type_oid": 700, "type_name": "float4"}

    snapshot = contract.FIXTURES / "snapshot.postgres.json"
    other = contract.write_snapshot(tmp_path, "postgres", real)
    ddl = "CREATE TABLE extra.edge (id bigint NOT NULL, nu {});"
    one = written(tmp_path, ddl.format("numeric(66,2)"), "one.sql")
    two = written(tmp_path, ddl.format("inet"), "two.sql")
    if limited:
        root = empty(tmp_path)
        query = written(tmp_path, "SELECT id FROM extra.edge", "q.sql")
        options = ("--module", "new.pietto", "--queries", query)
    else:
        source = (
            "shape Edge:\n    id: Int\n    nu: Decimal(20, 4) | None\n\n"
            'source edge: Edge = postgres.table("extra.edge")\n'
        )
        root = cli.project(tmp_path, {"main.pietto": source})
        options = ()
    for pair in ((snapshot, other), (one, two)):
        for first, second in (pair, pair[::-1]):
            kind, message = refused(
                root, "postgres", "--from", first, "--from", second, *options
            )
            assert kind == "draft_input_mismatch"
            assert message.endswith("describe extra.edge differently.")

    # A declared Decimal reads both of these, even though neither names its digits.
    one.write_text(ddl.format("numeric"))
    two.write_text(ddl.format("decimal"))
    for first, second in ((one, two), (two, one)):
        run = contract.draft(
            root, "postgres", "--from", first, "--from", second, *options
        )
        assert run.code == 0, run.json["errors"]
        (entry,) = run.json["contract"]["sources"]
        assert [f["name"] for f in entry["fields"]] == (
            ["id"] if limited else ["id", "nu"]
        )


@pytest.mark.parametrize(
    ("name", "change"),
    [
        ("nu", {"typmod": 329_730}),  # the display still says numeric
        ("nu", {"type": "numeric(5,-2)"}),  # the modifier still says unconstrained
        ("nn", {"type": "numeric(5,-1)", "typmod": 329_731}),
        ("wide", {"type": "numeric(66,0)", "typmod": 4_325_380}),
    ],
)
def test_numeric_typmods_must_agree_across_inputs(
    tmp_path: Path, name: str, change: dict
):
    def changed(document: dict) -> None:
        columns = contract.relation(document, "extra", "edge")["columns"]
        next(c for c in columns if c["name"] == name).update(change)

    root = empty(tmp_path / "project")
    dump = contract.FIXTURES / "dump.postgres.sql"
    snapshot = contract.write_snapshot(tmp_path, "postgres", changed)
    for first, second in ((dump, snapshot), (snapshot, dump)):
        assert refused(root, "postgres", "--from", first, "--from", second) == (
            "draft_input_mismatch",
            f"{first} and {second} describe extra.edge differently.",
        )


def test_a_declared_decimal_reads_a_negative_scale_from_either_input(tmp_path: Path):
    source = (
        "shape Edge:\n    id: Int\n    nn: Decimal(20, 4) | None\n\n"
        'source edge: Edge = postgres.table("extra.edge")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": source})
    dump = contract.FIXTURES / "dump.postgres.sql"
    snapshot = contract.FIXTURES / "snapshot.postgres.json"
    for file in (snapshot, dump):
        run = contract.draft(root, "postgres", "--from", file)
        assert run.code == 0, run.json["errors"]
        (entry,) = run.json["contract"]["sources"]
        assert [f["name"] for f in entry["fields"]] == ["id", "nn"]
        representation = entry["fields"][1]["representation"]
        assert representation["storage"] == {
            "kind": "pg_numeric",
            "precision": None,
            "scale": None,
        }
        assert representation["domain"] == {
            "kind": "decimal",
            "precision": 20,
            "scale": 4,
        }
        assert [
            (i["detail"], i["note"]) for i in run.json["review"] if i["column"] == "nn"
        ] == [
            (
                "source_domain_unproven",
                "decimal(20, 4) promises that numeric(5,-2) holds no value of more than 4 "
                "decimal places or 16 digits before the point",
            )
        ]


def test_invalid_numeric_modifiers_do_not_give_a_decimal_storage(tmp_path: Path):
    invalid = [
        "numeric()",
        "decimal()",
        "dec()",
        "numeric(0,-2)",
        "decimal(1001,-2)",
        "dec(1,-1001)",
        "numeric(1,1001)",
        "numeric(5,-)",
        "app.numeric(5,-2)",
    ]
    columns = ", ".join(f"bad{i} {kind}" for i, kind in enumerate(invalid))
    fields = "".join(f"    bad{i}: Decimal(5, 0) | None\n" for i in range(len(invalid)))
    dump = written(
        tmp_path,
        "CREATE TABLE edge (nu numeric, nd decimal(5), "
        f"nc pg_catalog.numeric(5,0), {columns});",
    )
    source = (
        "shape Edge:\n    nu: Decimal(5, 0) | None\n    nd: Decimal(5, 0) | None\n"
        f"    nc: Decimal(5, 0) | None\n{fields}\n"
        'source edge: Edge = postgres.table("edge")\n'
    )
    root = cli.project(tmp_path, {"main.pietto": source})
    run = contract.draft(root, "postgres", "--from", dump)
    assert run.code == 0, run.json["errors"]
    (entry,) = run.json["contract"]["sources"]
    assert [f["name"] for f in entry["fields"]] == ["nu", "nd", "nc"]
    assert notes(run.json, "source_column_unrepresentable") == [
        f"no postgres storage describes {kind}" for kind in invalid
    ]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_enum_columns_must_agree_in_both_orders(tmp_path: Path, dialect: str):
    root = empty(tmp_path / "project")
    if dialect == "postgres":
        ddl = (
            "CREATE TYPE app.mood AS ENUM ('ok','sad');"
            "CREATE TABLE app.person (id bigint, mood app.mood);"
        )
        other = ddl.replace("app.mood", "app.feeling")
    else:
        ddl = (
            "CREATE TABLE app.person (id bigint,"
            " mood enum('ok','sad') COLLATE utf8mb4_bin);"
        )
        other = ddl.replace("utf8mb4_bin", "utf8mb4_0900_bin")

    def disagree(one: Path, two: Path) -> None:
        for first, second in ((one, two), (two, one)):
            kind, message = refused(root, dialect, "--from", first, "--from", second)
            assert kind == "draft_input_mismatch" and "app.person" in message

    one = written(tmp_path, ddl, "one.sql")
    two = written(tmp_path, ddl, "two.sql")
    run = drafted(root, dialect, "--from", one, "--from", two)
    (person,) = run["contract"]["sources"]
    assert person["fields"][1]["representation"]["domain"]["labels"] == ["ok", "sad"]
    two.write_text(ddl.replace("'ok','sad'", "'sad','ok'"), encoding="utf-8")
    disagree(one, two)
    two.write_text(other, encoding="utf-8")
    disagree(one, two)

    if dialect == "mysql":
        # The unsupported character set leaves both columns out of a new shape.
        one.write_text(ddl.replace("utf8mb4_bin", "latin1_bin"), encoding="utf-8")
        two.write_text(
            ddl.replace("utf8mb4_bin", "latin1_swedish_ci"), encoding="utf-8"
        )
        disagree(one, two)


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


def test_a_dump_declares_the_enums_of_its_columns(tmp_path: Path):
    dump = """CREATE TYPE app.mood AS ENUM (
    'sad',
    'ok',
    'happy'
);
ALTER TYPE app.mood OWNER TO postgres;
CREATE TYPE app."Work State" AS ENUM ('in progress', 'done');
CREATE TYPE app.size AS ENUM ('s', 'l');
CREATE TYPE app.gone AS ENUM ('x');
CREATE TYPE app.pair AS (a integer);
CREATE TABLE app.person (id bigint, mood app.mood NOT NULL, was app.mood, size app.size
  DEFAULT 's'::app.size, st app."Work State", many app.mood[], gone app.gone, p app.pair);
ALTER TYPE app.size ADD VALUE 'm' BEFORE 'l';
ALTER TYPE app.size ADD VALUE IF NOT EXISTS 'xl';
ALTER TYPE app.size RENAME VALUE 's' TO 'xs';
ALTER TYPE app.gone SET SCHEMA other;"""
    run = drafted(
        empty(tmp_path / "project"), "postgres", "--from", written(tmp_path, dump)
    )
    source = run["module"]["source"]
    assert "export enum Mood, enum Size, shape Person, source person\n" in source
    # In the order that the server sorts them in, after every change of the type.
    assert "\nenum Mood: sad, ok, happy\n\nenum Size: xs, m, l, xl\n" in source
    assert "    mood: Mood\n    was: Mood | None\n    size: Size | None\n\n" in source
    (entry,) = run["contract"]["sources"]
    assert entry["fields"][3]["representation"] == {
        "storage": {"kind": "pg_enum", "schema": "app", "name": "size"},
        "nullable": True,
        "domain": {"kind": "enum", "labels": ["xs", "m", "l", "xl"]},
    }
    assert notes(run, "source_column_unrepresentable") == [
        "Work State has labels that are no names, such as in progress: read it as Text "
        'through a view with "st"::text; the shape leaves it out',
        *(
            f"no postgres storage describes app.{kind}; the shape leaves it out"
            for kind in ("mood[]", "gone", "pair")
        ),
    ]


def test_a_mysql_dump_declares_an_enum_for_each_column(tmp_path: Path):
    dump = """CREATE DATABASE app; USE app;
CREATE TABLE person (id bigint, mood enum('no','ok','left') NOT NULL, st enum('in progress','it''s'),
  old enum('a','b') CHARACTER SET latin1, twice enum('ok','OK'),
  apart enum('ok','OK') COLLATE utf8mb4_0900_as_cs) DEFAULT CHARSET=utf8mb4;"""
    run = drafted(
        empty(tmp_path / "project"), "mysql", "--from", written(tmp_path, dump)
    )
    # `no` and `left` are words of Pietto that name a label all the same.
    source = run["module"]["source"]
    assert "\nenum PersonMood: no, ok, left\n\nenum PersonApart: ok, OK\n" in source
    assert "    mood: PersonMood\n    apart: PersonApart | None\n" in source
    (entry,) = run["contract"]["sources"]
    assert entry["fields"][1]["representation"] == {
        "storage": {"kind": "my_enum"},
        "nullable": False,
        "domain": {"kind": "enum", "labels": ["no", "ok", "left"]},
    }
    assert notes(run, "source_column_unrepresentable") == [
        f"{ST_WAY['mysql']}; the shape leaves it out",
        "no mysql storage describes enum('a','b'); the shape leaves it out",
        "the collation of twice takes its labels ok and OK for one: give the column one that "
        "tells them apart, such as utf8mb4_0900_as_cs; the shape leaves it out",
    ]


ST_WAY = {
    "postgres": "Work State has labels that are no names, such as in progress: read it as Text "
    'through a view with "st"::text',
    "mysql": "st has labels that are no names, such as in progress: read it as Text through a "
    "column of its own, VARCHAR(11) CHARACTER SET utf8mb4 AS (CAST(`st` AS CHAR CHARACTER SET "
    "utf8mb4)) STORED",
}


@pytest.mark.parametrize("label", ("", "in progress"))
@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_shape_with_an_enum_that_no_module_declares_loses_the_entry_of_its_column(
    tmp_path: Path, dialect: str, label: str
):
    """An entry with the label would block each query of the project."""
    labels = f"'{label}','done'"
    dump = {
        "postgres": "CREATE SCHEMA app;\n"
        f'CREATE TYPE app."Work State" AS ENUM ({labels});\n'
        'CREATE TABLE app.job (id bigint NOT NULL, st app."Work State");',
        "mysql": "CREATE DATABASE app; USE app;\n"
        f"CREATE TABLE job (id bigint NOT NULL, st enum({labels})) DEFAULT CHARSET=utf8mb4;",
    }[dialect]
    root = empty(tmp_path / "project")
    (root / "main.pietto").write_text(
        "enum State: done\n\nshape Job:\n    id: Int\n    st: State | None\n\n"
        f'source job: Job = {dialect}.table("app.job")\n',
        encoding="utf-8",
    )
    run = contract.draft(root, dialect, "--from", written(tmp_path, dump)).json
    (entry,) = run["contract"]["sources"]
    assert [field["name"] for field in entry["fields"]] == ["id"]
    (note,) = notes(run, "source_column_unrepresentable")
    shown = label or "the empty one"
    assert note.startswith(
        ST_WAY[dialect].partition("in progress")[0]
        + f"{shown}: read it as Text through a "
    )


def test_mysql_enum_labels_are_distinct_names_and_never_type_attributes(tmp_path: Path):
    dump = """CREATE DATABASE app; USE app;
CREATE TABLE job (id bigint, kind enum('unsigned','signed'),
  twice enum('ok','ok') COLLATE utf8mb4_bin, st enum('')) DEFAULT CHARSET=utf8mb4;"""
    run = drafted(
        empty(tmp_path / "project"), "mysql", "--from", written(tmp_path, dump)
    )
    (entry,) = run["contract"]["sources"]
    assert [field["name"] for field in entry["fields"]] == ["id", "kind"]
    assert "enum JobKind: unsigned, signed" in run["module"]["source"]
    twice, empty_label = notes(run, "source_column_unrepresentable")
    assert "twice repeats the label ok" in twice
    assert "VARCHAR(1)" in empty_label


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
        NEGATIVE_SCALE_NOTE,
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
    (source,) = run["contract"]["sources"]
    assert {
        field["column"]: field["representation"]["domain"].get("collation")
        for field in source["fields"]
    } == {
        "id": None,
        "a": "utf8mb4_bin",
        "b": "utf8mb4_bin",
        "e": "utf8mb4_0900_bin",
    }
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
    # The key of a table that is not STRICT holds NULL, but for INTEGER PRIMARY KEY.
    loose = "id INT PRIMARY KEY, code VARCHAR(9), at DATETIME, fee DECIMAL(9, 2), x"
    alias = sqlite.splitlines()[0] + f"CREATE TABLE loose ({loose});"
    run = drafted(root, "sqlite", "--from", written(tmp_path, alias))
    assert (
        "    id: Int\n    n: Text\n    a_key = unique(id)\n"
        in (run["module"]["source"])
    )
    assert (
        "shape Loose:\n    id: Int | None\n    code: Text | None\n"
        "    at: Timestamp | None\n    loose_key = unique(id)\n"
    ) in run["module"]["source"]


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


def test_mysql_dbt_leaves_column_visibility_to_the_dump(tmp_path: Path):
    root = empty(tmp_path / "project")
    artifacts = dbt(
        tmp_path, ("manifest", '"adapter_type":"duckdb"', '"adapter_type":"mysql"')
    )
    path = tmp_path / "catalog.json"
    catalog = json.loads(path.read_text(encoding="utf-8"))
    orders = catalog["sources"]["source.shop.raw.raw_orders"]
    orders["columns"] = {k: orders["columns"][k] for k in ("id", "customer_id")}
    path.write_text(json.dumps(catalog), encoding="utf-8")
    ddl = "CREATE TABLE raw.raw_orders (id BIGINT, customer_id BIGINT INVISIBLE);"
    dump = written(tmp_path, ddl)
    query = written(tmp_path, "SELECT * FROM raw.raw_orders", "q.sql")
    for files in ((*artifacts, "--from", dump), ("--from", dump, *artifacts)):
        run = drafted(root, "mysql", *files, "--queries", query)
        (entry,) = run["contract"]["sources"]
        assert [f["column"] for f in entry["fields"]] == ["id"]
    other = written(tmp_path, ddl.replace("INVISIBLE", "VISIBLE"), "other.sql")
    for first, last in ((dump, other), (other, dump)):
        assert refused(root, "mysql", "--from", first, *artifacts, "--from", last) == (
            "draft_input_mismatch",
            f"{first} and {last} describe raw.raw_orders differently.",
        )


def test_dbt_mismatch_names_inputs_in_order(tmp_path: Path):
    root = empty(tmp_path / "project")
    _, catalog, _, manifest = dbt(tmp_path)
    snapshot = contract.write_snapshot(
        tmp_path, "duckdb", name="catalog.json with manifest.json and orders.json"
    )
    other = written(tmp_path, "CREATE TABLE extra_table (id BIGINT);")
    for a, b in ((catalog, manifest), (manifest, catalog)):
        pair = f"{a} with {b}"
        for files, first, last in (
            ((a, b, snapshot), pair, snapshot),
            ((snapshot, a, b), snapshot, pair),
            ((other, a, b, snapshot), pair, snapshot),
            ((a, snapshot, b), snapshot, pair),
        ):
            options = [arg for file in files for arg in ("--from", file)]
            assert refused(root, "duckdb", *options) == (
                "draft_input_mismatch",
                f"{first} and {last} describe main.orders differently.",
            )


def test_dbt_files_leave_the_first_conflict_and_review_order_unchanged(tmp_path: Path):
    root = empty(tmp_path / "project")
    artifacts = dbt(tmp_path)
    ddl = "CREATE TABLE extra_table (id BIGINT); INSERT INTO extra_table VALUES (1);"
    dump = written(tmp_path, ddl)
    first = drafted(root, "duckdb", *artifacts, "--from", dump)
    assert notes(first, "ddl_statement_not_admitted")
    assert drafted(root, "duckdb", "--from", dump, *artifacts) == first

    snapshot = contract.write_snapshot(tmp_path, "duckdb", name="snapshot.json")
    dump.write_text("CREATE TABLE orders (id BIGINT);", encoding="utf-8")
    options = (*artifacts, "--from", dump, "--from", snapshot)
    assert refused(root, "duckdb", *options) == (
        "draft_input_mismatch",
        f"{dump} and {snapshot} describe main.orders differently.",
    )


def test_dbt_reads_a_postgres_numeric_with_negative_scale(tmp_path: Path):
    options = dbt(
        tmp_path,
        ("manifest", '"adapter_type":"duckdb"', '"adapter_type":"postgres"'),
        ("catalog", "DECIMAL(12,2)", "numeric(5,-2)"),
    )
    queries = written(tmp_path, "SELECT id, total FROM main.orders", "q.sql")
    run = drafted(empty(tmp_path), "postgres", *options, "--queries", queries)
    assert notes(run, "source_column_unrepresentable") == [NEGATIVE_SCALE_NOTE]
    (entry,) = run["contract"]["sources"]
    assert [f["name"] for f in entry["fields"]] == ["id"]

    source = (
        "shape Orders:\n    id: Int\n    total: Decimal(20, 4) | None\n\n"
        'source orders: Orders = postgres.table("main.orders")\n'
    )
    root = cli.project(tmp_path / "manual", {"main.pietto": source})
    manual = contract.draft(root, "postgres", *options)
    assert manual.code == 0, manual.json["errors"]
    (entry,) = manual.json["contract"]["sources"]
    assert [f["name"] for f in entry["fields"]] == ["id", "total"]
    assert entry["fields"][1]["representation"]["storage"] == {
        "kind": "pg_numeric",
        "precision": None,
        "scale": None,
    }


def test_a_relationship_of_a_dbt_source_is_drafted(tmp_path: Path):
    """Its test names no attached node; the argument `to` tells the parent from the child."""
    fixtures = contract.FIXTURES.parent / "import_dbt"
    options: list[str | Path] = []
    for kind in ("catalog", "manifest"):
        options += ["--from", fixtures / f"{kind}.json"]
    queries = written(
        tmp_path, "SELECT * FROM raw.orders; SELECT * FROM raw.customers", "q.sql"
    )
    run = drafted(
        empty(tmp_path / "project"), "postgres", *options, "--queries", queries
    )
    assert (
        "relationship OrdersCustomers(child: Orders, parent: Customers): "
        "child.customer_id == parent.id\n"
    ) in run["module"]["source"]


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
        ("sqlite", [], "the generated columns of a SQLite table"),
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


def test_a_dbt_catalog_of_another_target_is_refused(tmp_path: Path):
    """`dbt build` for one target leaves the catalog that `docs generate` wrote for another."""
    root = empty(tmp_path / "project")
    other = ("catalog", '"schema":"raw"', '"schema":"raw_prod"')
    kind, text = refused(root, "duckdb", *dbt(tmp_path, other))
    assert kind == "draft_input_mismatch"
    assert "as shop.raw_prod.raw_" in text and "names it shop.raw.raw_" in text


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
            ("tokyo", pa.timestamp("us", tz="Asia/Tokyo")),
            ("nanos", pa.timestamp("ns", tz="UTC")),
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
    assert shapes(run["module"]["source"]) == {COLUMNS + "\n    zoned: Instant | None"}
    assert 'source orders: Orders = duckdb.arrow("orders")\n' in run["module"]["source"]
    left = notes(run, "source_column_unrepresentable")
    assert [note.split(";")[0].split("describes ")[1] for note in left] == [
        "arrow integer of another width",
        "arrow LargeUtf8",
        "arrow dictionary",
        "arrow timestamp with another unit or time zone",
        "arrow List",
    ]
    (times,) = [item for item in run["review"] if "arrow timestamp" in item["note"]]
    assert times["related"] == ["tokyo", "nanos"]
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
