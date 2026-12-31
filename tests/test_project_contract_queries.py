"""`pietto contract draft --queries` declares only what the queries read of the inputs, and
proposes a relationship for a join whose one side covers a key."""

import re
import subprocess
import sys
from pathlib import Path

import pytest

import _pietto_cli_public as cli
import _pietto_project_contract as contract

DDL = """
CREATE TABLE person (id bigint PRIMARY KEY, boss bigint, name text NOT NULL, "Zip" text);
CREATE TABLE sale (
    id bigint PRIMARY KEY, person_id bigint NOT NULL, sold date, note text, total numeric(12,2),
    unread bigint
);
CREATE TABLE line (sale_id bigint NOT NULL, n bigint NOT NULL, part text, PRIMARY KEY (sale_id, n));
CREATE TABLE note (sale_id bigint REFERENCES sale (id), body text);
"""


def limited(
    directory: Path,
    queries: str | bytes,
    *options: str | Path,
    dialect: str = "postgres",
    ddl: str = DDL,
) -> cli.Run:
    """The draft of `queries` over the tables of `ddl`, into a new module."""
    root = cli.project(directory, {"main.pietto": "shape Unused:\n    a: Int\n"})
    (directory / "schema.sql").write_text(ddl)
    data = queries.encode() if isinstance(queries, str) else queries
    (directory / "q.sql").write_bytes(data)
    return contract.draft(
        root,
        dialect,
        *("--from", directory / "schema.sql", "--queries", directory / "q.sql"),
        *(options or ("--module", "new.pietto")),
    )


def drafted(
    directory: Path, queries: str | bytes, **inputs: str
) -> tuple[dict[str, list[str]], list, list]:
    """The columns of each shape, the relationships' predicates and the review."""
    run = limited(directory, queries, **inputs)
    assert run.code == 0, run.json["errors"]
    shapes: dict[str, list[str]] = {}
    fields: list[str] = []
    joins = []
    for part in run.json["module"]["source"].split("\n\n"):
        for one in part.strip().splitlines():
            if one.startswith("shape "):
                fields = shapes[one[6:-1]] = []
            elif one.startswith("    ") and ": " in one:
                fields.append(one.split(":")[0].strip())
            elif one.startswith("relationship "):
                joins.append(one.split("): ")[1])
    return shapes, joins, run.json["review"]


@pytest.mark.parametrize(
    ("queries", "shapes", "joins"),
    [
        # An alias, a column of a function, a filter, a grouping and an ordering name.
        (
            "SELECT p.name AS n, lower(s.note) FROM person p, sale AS s WHERE s.sold > "
            "'2020-01-01' GROUP BY 1, 2 HAVING max(s.total) > 1 ORDER BY n;",
            {"Person": ["name"], "Sale": ["sold", "note", "total"]},
            [],
        ),
        # The child is the side whose columns cover no key; the parent's id is its key.
        (
            "SELECT name FROM sale JOIN person ON person.id = person_id AND name <> 'x'",
            {"Person": ["id", "name"], "Sale": ["person_id"]},
            ["child.person_id == parent.id"],
        ),
        # A WHERE equality is a join too, in brackets and under AND alone.
        (
            "SELECT 1 FROM sale s, person p, line l "
            "WHERE (p.id = s.person_id) AND (s.id = l.sale_id OR p.id = l.n)",
            {"Person": ["id"], "Sale": ["id", "person_id"], "Line": ["sale_id", "n"]},
            ["child.person_id == parent.id"],
        ),
        # Through a common table expression used twice, and a subquery's renamed column.
        (
            "WITH s AS (SELECT person_id AS who, id FROM sale) SELECT a.id FROM s a JOIN s b "
            "ON a.id = b.id JOIN (SELECT id AS k FROM person) p ON p.k = a.who",
            {"Person": ["id"], "Sale": ["id", "person_id"]},
            ["child.person_id == parent.id"],
        ),
        # A computed column is no column: it joins nothing.
        (
            "SELECT 1 FROM sale JOIN (SELECT id + 1 AS k FROM person) p ON p.k = person_id",
            {"Person": ["id"], "Sale": ["person_id"]},
            [],
        ),
        # The declared foreign key is not proposed a second time.
        (
            "SELECT body FROM note JOIN sale ON sale.id = note.sale_id",
            {"Sale": ["id"], "Note": ["sale_id", "body"]},
            ["child.sale_id == parent.id"],
        ),
        # EXISTS reads no column for its `*`; a correlated subquery sees the outer row.
        (
            "SELECT s.id FROM sale s WHERE EXISTS (SELECT * FROM line WHERE sale_id = s.id)",
            {"Sale": ["id"], "Line": ["sale_id"]},
            ["child.sale_id == parent.id"],
        ),
        # `*` reads each column, USING pairs its columns, count(*) reads none and keeps all.
        (
            "SELECT l.* FROM line l; SELECT count(*) FROM note; "
            "SELECT id FROM sale a JOIN sale b USING (id)",
            {
                "Line": ["sale_id", "n", "part"],
                "Note": ["sale_id", "body"],
                "Sale": ["id"],
            },
            ["child.sale_id == parent.id"],
        ),
        # Set operations, windows, CASE, IN and a scalar subquery.
        (
            "SELECT CASE WHEN id IN (1, 2) THEN boss END FROM person UNION ALL "
            "SELECT sum(total) OVER (PARTITION BY sold ORDER BY note) FROM sale "
            "WHERE id > (SELECT max(n) FROM line) ORDER BY 1 LIMIT 5",
            {
                "Person": ["id", "boss"],
                "Sale": ["id", "sold", "note", "total"],
                "Line": ["n"],
            },
            [],
        ),
        # An alias of the select list is the bare name of ORDER BY, and a column in an expression.
        (
            "SELECT note AS sold FROM sale ORDER BY sold; SELECT id AS n FROM line, sale "
            "ORDER BY n + 1",
            {"Sale": ["id", "note"], "Line": ["n"]},
            [],
        ),
        # An inner query's alias and a table function whose columns no input states: the name may
        # be the outer table's.
        (
            "SELECT 1 FROM sale s WHERE EXISTS (SELECT part AS note FROM line WHERE note = 'x') "
            "AND EXISTS (SELECT 1 FROM generate_series(1, 2) g (k) WHERE total = k)",
            {"Sale": ["note", "total"], "Line": ["part"]},
            [],
        ),
        # A byte order mark before the first statement.
        ("\ufeffSELECT name FROM person", {"Person": ["name"]}, []),
    ],
    ids="clauses join where cte computed declared exists star nested order maybe mark".split(),
)
def test_a_draft_declares_what_the_queries_read(
    tmp_path: Path, queries: str, shapes: dict, joins: list
):
    found = drafted(tmp_path, queries)
    assert (found[0], found[1]) == (shapes, joins)


CORRELATED = """CREATE TABLE customer (id bigint PRIMARY KEY, region bigint);
CREATE TABLE orders (id bigint, customer bigint, amount bigint);
"""


@pytest.mark.parametrize(
    ("dialect", "ddl"),
    [
        ("postgres", CORRELATED),
        ("mysql", "CREATE DATABASE shop; USE shop;\n" + CORRELATED),
        ("duckdb", CORRELATED),
        (
            "sqlite",
            CORRELATED.replace(");", ") STRICT;").replace("bigint", "INTEGER"),
        ),
    ],
)
def test_a_table_of_the_outer_query_may_have_the_name_of_a_column(
    tmp_path: Path, dialect: str, ddl: str
):
    shapes, joins, review = drafted(
        tmp_path,
        "SELECT 1 FROM customer WHERE EXISTS (SELECT 1 FROM orders "
        "WHERE orders.customer = customer.id AND amount > customer.region)",
        dialect=dialect,
        ddl=ddl,
    )
    assert shapes == {"Customer": ["id", "region"], "Orders": ["customer", "amount"]}
    assert joins == ["child.customer == parent.id"]
    assert [i for i in review if i["detail"].endswith("_missing")] == []


def test_a_field_of_a_duckdb_column_goes_before_an_outer_table(tmp_path: Path):
    ddl = "CREATE TABLE customer (id BIGINT PRIMARY KEY); CREATE TABLE o (customer {}, a BIGINT);"
    query = (
        "SELECT 1 FROM customer WHERE EXISTS (SELECT 1 FROM o WHERE customer.id = o.a)"
    )
    for kind in ("JSON", "STRUCT(id BIGINT)", "pair"):
        shapes, joins, _ = drafted(
            tmp_path / kind[:4], query, dialect="duckdb", ddl=ddl.format(kind)
        )
        # The outer column is declared too, since the inputs do not tell which of them it is.
        assert shapes["Customer"] == ["id"] and joins == []


@pytest.mark.parametrize(
    ("dialect", "note"),
    [
        ("postgres", ["body"]),
        ("mysql", ["body"]),
        ("duckdb", ["id", "body"]),
        ("sqlite", ["body"]),
    ],
)
def test_the_bare_name_of_a_table(tmp_path: Path, dialect: str, note: list[str]):
    ddl = "CREATE TABLE sale (id {0}, note {0}); CREATE TABLE note (id {0}, body {0});"
    ddl = ddl.format("INTEGER" if dialect == "sqlite" else "bigint")
    shapes, _, _ = drafted(
        tmp_path,
        "SELECT 1 FROM sale WHERE EXISTS (SELECT 1 FROM note WHERE note = body)",
        dialect=dialect,
        ddl={
            "mysql": "CREATE DATABASE shop; USE shop; " + ddl,
            "sqlite": ddl.replace(");", ") STRICT;"),
        }.get(dialect, ddl),
    )
    # The outer table's column goes before the row of the table, but in DuckDB, whose sale then
    # has no column that is read and keeps all.
    assert shapes["Note"] == note
    assert shapes["Sale"] == (["id", "note"] if dialect == "duckdb" else ["note"])
    if dialect == "postgres":
        query = "SELECT 1 FROM note WHERE EXISTS (SELECT sale FROM sale) AND note IS NOT NULL"
        shapes, _, review = drafted(tmp_path / "row", query, ddl=ddl)
        assert shapes == {"Sale": ["id", "note"], "Note": ["id", "body"]}
        assert [i for i in review if i["detail"] == "source_column_missing"] == []


ON_K, ON_V = "child.k == parent.k", "child.v == parent.id"
NESTED = {"X": ["v"], "B": ["id", "k"], "C": ["k", "w"]}, [ON_K, ON_V]
CHAIN = {"X": ["k", "v"], "B": ["id"], "C": ["k", "w"]}, [ON_K, ON_V]


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb", "sqlite"])
def test_using_joins_the_tables_that_the_target_compares(tmp_path: Path, dialect: str):
    ddl = (
        "CREATE TABLE x (id {0} PRIMARY KEY, k {0}, v {0}); "
        "CREATE TABLE b (id {0} PRIMARY KEY, k {0}); CREATE TABLE c (k {0} PRIMARY KEY, w {0});"
        "CREATE TABLE y (id {0} PRIMARY KEY);"
    ).format("INTEGER" if dialect == "sqlite" else "bigint")
    ddl = {
        "mysql": "CREATE DATABASE shop; USE shop; " + ddl,
        "sqlite": ddl.replace(");", ") STRICT;"),
    }.get(dialect, ddl)
    ddl += "CREATE VIEW u AS SELECT 1 AS k;"
    # The columns of the view are not known, and it may have the column too.
    behind_a_view = (
        "u JOIN b ON b.id = 1 JOIN c USING (k)",
        {"B": ["id", "k"], "C": ["k", "w"]},
    )
    own_k = (
        {"X": ["k", "v"], "B": ["k"], "C": ["k", "w"], "Y": ["id"]},
        [ON_K, ON_V, "child.k == parent.id"],
    )
    cases = [
        ("c JOIN x USING (k) JOIN (b JOIN y ON k = y.id) ON x.v = y.id", *own_k),
        # The tables before the parentheses are no part of the join in them.
        ("x LEFT JOIN (b JOIN c USING (k)) ON x.v = b.id", *NESTED),
        ("x JOIN (b NATURAL JOIN c) ON x.v = b.id", *NESTED),
        (
            "x, (b JOIN c USING (k))",
            {"X": ["id", "k", "v"], "B": ["k"], "C": ["k", "w"]},
            [ON_K],
        ),
        # A column that USING merged is each of its tables'.
        (
            "x JOIN b USING (k) JOIN c USING (k)",
            {"X": ["k"], "B": ["k"], "C": ["k", "w"]},
            [ON_K, ON_K],
        ),
    ]
    if dialect == "duckdb":
        # It takes the tables that USING merged before x, which has the column too.
        nested = "x JOIN (b JOIN c USING (k)) ON x.v = b.id"
        cases += [
            (f"{nested} JOIN c d USING (k)", *NESTED),
            (
                f"{nested} JOIN b e ON k = e.id",
                NESTED[0],
                [ON_K, ON_V, "child.k == parent.id"],
            ),
        ]
    if dialect == "sqlite":
        # It compares the first table alone that has the column, where the others refuse the join.
        cases += [
            ("x JOIN b ON x.v = b.id JOIN c USING (k)", *CHAIN),
            ("x JOIN b ON x.v = b.id NATURAL JOIN c", *CHAIN),
            ("x, b JOIN c USING (k) WHERE x.v = b.id", *CHAIN),
            (
                "x JOIN (b JOIN c ON b.id = c.w) ON x.v = b.id JOIN c d USING (k)",
                CHAIN[0],
                [*CHAIN[1], "child.w == parent.id"],
            ),
            (*behind_a_view, []),
        ]
    else:
        # JOIN goes before a comma.
        cases += [
            ("c JOIN x USING (k), b JOIN y ON k = y.id WHERE x.v = y.id", *own_k),
            ("x, b JOIN c USING (k) WHERE x.v = b.id", *NESTED),
            (*behind_a_view, [ON_K]),
        ]
    for n, (tables, shapes, joins) in enumerate(cases):
        query = f"SELECT c.w FROM {tables}"
        found = drafted(tmp_path / str(n), query, dialect=dialect, ddl=ddl)
        assert found[0] == shapes, query
        assert sorted(found[1]) == sorted(joins), query


@pytest.mark.parametrize("dialect", ["duckdb", "sqlite"])
def test_all_columns_leave_out_the_merged_one_alone(tmp_path: Path, dialect: str):
    # x has the column of USING too and is no part of it on DuckDB, nor is b on SQLite.
    integer, strict, tables = {
        "duckdb": ("bigint", "", "x JOIN (b JOIN c USING (k)) ON x.v = b.id"),
        "sqlite": ("INTEGER", "STRICT", "x JOIN b ON x.v = b.id JOIN c USING (k)"),
    }[dialect]
    ddl = (
        f"CREATE TABLE x (id {integer} PRIMARY KEY, k {integer}, v {integer}) {strict};"
        f"CREATE TABLE b (id {integer} PRIMARY KEY, k {integer}) {strict};"
        f"CREATE TABLE c (k {integer} PRIMARY KEY, w {integer}) {strict};"
    )
    query = (
        f"WITH s(a, d, e, f, bk, cw) AS (SELECT * FROM {tables}) "
        "SELECT cw FROM s JOIN x y ON s.bk = y.id"
    )
    shapes, joins, _ = drafted(tmp_path, query, dialect=dialect, ddl=ddl)
    assert shapes == {"X": ["id", "k", "v"], "B": ["id", "k"], "C": ["k", "w"]}
    assert sorted(joins) == sorted([ON_K, ON_V, "child.k == parent.id"])


def places(
    directory: Path, dialect: str, ddl: str, tables: str, count: int
) -> list[str | None]:
    """Which column each place of `SELECT *` over `tables` has, as the join of the place with a
    table of its own shows it."""
    integer, strict = ("INTEGER", " STRICT") if dialect == "sqlite" else ("bigint", "")
    ddl = ddl.replace("bigint", integer).replace(");", f"){strict};")
    for n in range(count):
        ddl += f"CREATE TABLE y{n} (id {integer} PRIMARY KEY){strict};"
    names = ", ".join(f"c{n}" for n in range(count))
    joins = " ".join(f"JOIN y{n} ON s.c{n} = y{n}.id" for n in range(count))
    query = f"WITH s ({names}) AS (SELECT * FROM {tables}) SELECT 1 FROM s {joins}"
    *_, review = drafted(directory, query, dialect=dialect, ddl=ddl)
    found = {}
    for item in review:
        for pair in re.findall(r"(\w+\.\w+) = (\w+\.\w+)", item["note"]):
            for own, key in (pair, pair[::-1]):
                if re.fullmatch(r"y\d\.id", key):
                    found[int(key[1])] = own
    return [found.get(n) for n in range(count)]


STAR = (
    "CREATE TABLE x (id bigint PRIMARY KEY, k bigint, m bigint);"
    "CREATE TABLE b (m bigint, k bigint, z bigint PRIMARY KEY);"
    "CREATE TABLE c (w bigint PRIMARY KEY, k bigint);"
)


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb", "sqlite"])
def test_all_columns_stand_in_the_targets_order(tmp_path: Path, dialect: str):
    # Measured on PostgreSQL 18.6, MySQL 8.4.12, DuckDB 2.0.1 and SQLite 3.53.1.
    left = ["x.id", "x.k", "x.m", "b.z"]
    by_using, by_table = ["x.m", "x.k", "x.id", "b.z"], ["x.k", "x.m", "x.id", "b.z"]
    merged = {"postgres": by_using, "mysql": by_table}.get(dialect, left)
    first = by_table if dialect in ("postgres", "mysql") else left
    inner = {"sqlite": by_using}.get(dialect, merged)
    chain = {
        "postgres": ["x.k", "x.m", "x.id", "b.z", "c.w"],
        "mysql": ["x.k", "x.m", "x.id", "b.z", "c.w"],
    }.get(dialect, [*left, "c.w"])
    cases = [
        ("x JOIN b USING (m, k)", merged),
        ("x NATURAL JOIN b", first),
        ("b NATURAL JOIN x", ["b.m", "b.k", "b.z", "x.id"]),
        # MySQL begins with the right side.
        (
            "x RIGHT JOIN b USING (m, k)",
            ["b.m", "b.k", "b.z", "x.id"] if dialect == "mysql" else merged,
        ),
        ("c, x JOIN b USING (m, k)", ["c.w", "c.k", *merged]),
        # Brackets behind another table are a query of their own on SQLite.
        ("c JOIN (x JOIN b USING (m, k)) ON 1 = 1", ["c.w", "c.k", *inner]),
        ("(x JOIN b USING (m, k)) JOIN c ON 1 = 1", [*merged, "c.w", "c.k"]),
        ("x NATURAL JOIN b NATURAL JOIN c", chain),
    ]
    if dialect == "sqlite":
        cases += [
            # NATURAL takes the order of the right side.
            ("c, (x NATURAL JOIN b)", ["c.w", "c.k", *by_using]),
            # Of two columns k in the brackets USING merges the first alone.
            (
                "c JOIN (x JOIN b ON x.id = b.z) USING (k)",
                ["c.w", "c.k", "x.id", "x.m", "b.m", "b.k", "b.z"],
            ),
            (
                "c JOIN (x JOIN b USING (k) JOIN c d USING (k)) ON 1 = 1",
                ["c.w", "c.k", "x.k", "x.id", "x.m", "b.m", "b.z", "c.w"],
            ),
            # The names that SQLite gives to two equal ones are not followed.
            (
                "(x JOIN (c JOIN c d ON 1 = 1) ON 1 = 1) NATURAL JOIN (b JOIN b e ON 1 = 1)",
                [None] * 3,
            ),
        ]
    if dialect == "mysql":
        one = "(SELECT w FROM c) e"
        cases += [
            # So it does where the sides have no column in common, and with ON where another join
            # merges columns of what it gives.
            (f"x NATURAL RIGHT JOIN {one}", ["c.w", "x.id", "x.k", "x.m"]),
            (f"x RIGHT JOIN {one} ON 1 = 1", ["x.id", "x.k", "x.m", "c.w"]),
            (
                f"x RIGHT JOIN {one} ON 1 = 1 NATURAL JOIN b",
                ["x.k", "x.m", "c.w", "x.id", "b.z"],
            ),
        ]
    ddl = STAR if dialect != "mysql" else f"CREATE DATABASE shop; USE shop; {STAR}"
    for n, (tables, expected) in enumerate(cases):
        found = places(tmp_path / str(n), dialect, ddl, tables, len(expected))
        assert found == expected, tables


@pytest.mark.parametrize("dialect", ["postgres", "mysql", "duckdb", "sqlite"])
def test_a_place_behind_columns_that_are_not_known_is_of_no_column(
    tmp_path: Path, dialect: str
):
    ddl = STAR if dialect != "mysql" else f"CREATE DATABASE shop; USE shop; {STAR}"
    ddl += "CREATE VIEW u AS SELECT 1 AS q;"
    merged = dialect in ("postgres", "mysql")
    for n, (tables, expected) in enumerate(
        [
            ("c JOIN u ON 1 = 1 JOIN x ON 1 = 1", ["c.w", "c.k", None, None]),
            # The one that USING puts first is known.
            (
                "u JOIN x ON 1 = 1 JOIN b USING (k)",
                ["x.k" if merged else None, None, None],
            ),
            # Only one side has a known k: MySQL takes the order of that side's columns.
            (
                "u JOIN x USING (k, m)",
                ["x.k", "x.m", None] if dialect == "postgres" else [None] * 3,
            ),
        ]
    ):
        found = places(tmp_path / str(n), dialect, ddl, tables, len(expected))
        assert found == expected, tables


def test_a_name_behind_columns_that_are_not_known_is_not_missed(tmp_path: Path):
    ddl = STAR + "CREATE VIEW u AS SELECT 1 AS q;"
    query = "WITH s (p) AS (SELECT * FROM u JOIN x ON 1 = 1) SELECT m FROM s"
    *_, review = drafted(tmp_path, query, ddl=ddl)
    assert [i for i in review if i["detail"] == "source_column_missing"] == []


def test_all_columns_leave_out_the_invisible_ones(tmp_path: Path):
    ddl = (
        "USE shop; CREATE TABLE x (id bigint PRIMARY KEY, k bigint /*!80023 INVISIBLE */,"
        " m bigint); CREATE TABLE b (k bigint, m bigint, z bigint PRIMARY KEY);"
        "CREATE TABLE c (w bigint PRIMARY KEY, k bigint);"
    )
    for n, (tables, expected) in enumerate(
        [
            ("x, b", ["x.id", "x.m", "b.k", "b.m", "b.z"]),
            ("(SELECT x.* FROM x) s", ["x.id", "x.m"]),
            # NATURAL does not see it, and a name does.
            ("x NATURAL JOIN b", ["x.m", "x.id", "b.k", "b.z"]),
            # A merged column is the one of the join's first operand, and USING shows it unless
            # another USING or NATURAL joins what it gives.
            ("x JOIN b USING (k)", ["x.k", "x.id", "x.m", "b.m", "b.z"]),
            (
                "x JOIN b USING (k) JOIN c ON 1 = 1",
                ["x.k", "x.id", "x.m", "b.m", "b.z", "c.w"],
            ),
            (
                "x JOIN b USING (k) NATURAL JOIN c",
                ["x.id", "x.m", "b.m", "b.z", "c.w", "c.k"],
            ),
            ("x RIGHT JOIN b USING (k)", ["b.k", "b.m", "b.z", "x.id", "x.m"]),
        ]
    ):
        found = places(tmp_path / str(n), "mysql", ddl, tables, len(expected))
        assert found == expected, tables
    for n, (tables, pairs) in enumerate(
        [
            ("x JOIN b USING (k) NATURAL JOIN c", {"b.k = x.k"}),
            (
                "x RIGHT JOIN b USING (k) NATURAL JOIN c",
                {"b.k = x.k", "c.k = x.k", "b.k = c.k"},
            ),
            ("x JOIN b ON x.id = b.z NATURAL JOIN c", {"b.z = x.id", "b.k = c.k"}),
            ("c NATURAL JOIN (x JOIN b ON x.id = b.z)", {"b.z = x.id", "b.k = c.k"}),
        ]
    ):
        *_, review = drafted(
            tmp_path / f"natural{n}",
            f"SELECT 1 FROM {tables}",
            dialect="mysql",
            ddl=ddl,
        )
        notes = " ".join(item["note"] for item in review)
        found = re.findall(r"(\w+\.\w+) = (\w+\.\w+)", notes)
        assert {" = ".join(sorted(pair)) for pair in found} == pairs, tables
    for n, (columns, fields) in enumerate(
        [("k", ["k"]), ("x.*", ["id", "m"]), ("*", ["id", "m"])]
    ):
        shapes, *_ = drafted(
            tmp_path / f"own{n}", f"SELECT {columns} FROM x", dialect="mysql", ddl=ddl
        )
        assert shapes == {"X": fields}


def test_a_semi_join_shows_the_columns_of_its_left_side(tmp_path: Path):
    for n, (tables, expected) in enumerate(
        [
            ("x SEMI JOIN b USING (k) JOIN c ON 1 = 1", ["x.id", "x.k", "x.m", "c.w"]),
            (
                "x ANTI JOIN b ON x.k = b.z JOIN c USING (k)",
                ["x.id", "x.k", "x.m", "c.w"],
            ),
        ]
    ):
        found = places(tmp_path / str(n), "duckdb", STAR, tables, len(expected))
        assert found == expected, tables


def test_words_that_are_no_columns_are_not_missed(tmp_path: Path):
    inputs = {
        "mysql": (
            "CREATE DATABASE shop; USE shop; CREATE TABLE t (a bigint, b bigint, day bigint);",
            "SELECT TIMESTAMPDIFF(DAY, a, @start), TIMESTAMPADD(HOUR, 1, @@session.timestamp), "
            "GET_FORMAT(DATE, 'EUR') FROM t",
            {"T": ["a"]},
        ),
        # SQLite compares a table's name without letter case, as a column's, and reads the
        # select list's names in WHERE.
        "sqlite": (
            "CREATE TABLE t (a INTEGER, b INTEGER) STRICT;",
            "SELECT A + 1 AS n FROM MAIN.T WHERE n > 1; SELECT main.t.a FROM T",
            {"T": ["a"]},
        ),
    }
    for dialect, (ddl, query, shapes) in inputs.items():
        found = drafted(tmp_path / dialect, query, dialect=dialect, ddl=ddl)
        assert found[0] == shapes
        assert [i for i in found[2] if i["detail"].endswith("_missing")] == []


def test_a_join_of_types_that_do_not_compare_is_no_relationship(tmp_path: Path):
    ddl = """CREATE TABLE p (id bigint PRIMARY KEY, day date UNIQUE);
CREATE TABLE c (word text, n numeric(9, 2), at timestamp(6));
"""
    query = "SELECT 1 FROM c JOIN p ON p.{} = c.{}"
    for parent, child, compared in (
        ("id", "word", False),
        ("id", "at", False),
        ("id", "n", True),
        ("day", "at", True),
    ):
        _, joins, review = drafted(
            tmp_path / child / parent, query.format(parent, child), ddl=ddl
        )
        (note,) = [i["note"] for i in review if i["detail"] == "relationship_unproven"]
        assert joins == [f"child.{child} == parent.{parent}"] * compared
        assert ("no relationship is written" in note) != compared, note


def test_joins_that_prove_no_one_parent_stay_in_the_review(tmp_path: Path):
    _, joins, review = drafted(
        tmp_path,
        "SELECT 1 FROM person p JOIN person b ON p.id = b.id JOIN note ON body = b.name "
        "JOIN sale s ON s.person_id = p.id",
    )
    assert joins == ["child.person_id == parent.id"]
    notes = [i["note"] for i in review if i["detail"] == "relationship_unproven"]
    assert notes == [
        "the queries join note.body = person.name, where no side covers a key; "
        "no relationship is written",
        "the queries join person.id = person.id, where each side covers a key; "
        "no relationship is written",
        "note_sale_id_fkey joins columns the shapes leave out; no relationship is written",
        "person.id = sale.person_id is a join of the queries, not a declared foreign key: "
        "rows may break the relationship",
    ]


def test_names_that_the_inputs_do_not_have_are_listed(tmp_path: Path):
    shapes, _, review = drafted(
        tmp_path,
        'SELECT id, zip, "Zip" FROM person;\n\nSELECT a.x, sale.total FROM audit a, sale',
    )
    assert shapes == {"Person": ["id", "Zip"], "Sale": ["total"]}
    place = str(tmp_path / "q.sql")
    missing = {
        (i["detail"], i["note"]) for i in review if i["detail"].endswith("_missing")
    }
    assert missing == {
        (
            "source_column_missing",
            f"{place} line 1: no table of the query has the column zip",
        ),
        (
            "source_relation_missing",
            f"{place} line 3: no relation of the input is audit",
        ),
    }


@pytest.mark.parametrize(
    ("queries", "message"),
    [
        ("SELECT 1;\nDELETE FROM sale", "at line 2: "),
        ("SELECT id FROM", "is not read at line 1: "),
        ("SELECT id FROM sale extra words", "at line 1: "),
        ("SELECT 'a", "is not read: "),
        ("SELECT id INTO x FROM sale", "at line 1: "),
        (b"SELECT \xff", "is not UTF-8 text."),
        ("SELECT " + "+".join(["1"] * 6000), "more than 10000 tokens or 128 joins"),
        (
            "SELECT 1 FROM sale" + " CROSS JOIN sale" * 129,
            "more than 10000 tokens or 128 joins",
        ),
        ("SELECT " + "(" * 200 + "1" + ")" * 200, "recursion limit exceeded"),
        (
            "WITH a AS (SELECT * FROM sale x, sale y, sale z)"
            + "".join(
                f", {b} AS (SELECT * FROM {a} x, {a} y, {a} z)"
                for a, b in zip("abcdefgh", "bcdefghi", strict=True)
            )
            + " SELECT * FROM i",
            "more than 100000 output columns",
        ),
        # A comma joins too, and NATURAL pairs its columns with those of each table before.
        ("SELECT 1 FROM sale" + ", sale" * 129, "more than 128 joins"),
        (
            "WITH w AS (SELECT "
            + ", ".join(f"1 AS c{n}" for n in range(20))
            + ") SELECT 1 FROM w"
            + "".join(f" NATURAL JOIN w w{n}" for n in range(128)),
            "more than 100000 output columns",
        ),
        ("-" * (1024 * 1024 + 1), "exceeds 1048576 bytes."),
    ],
    ids="delete cut trailing quote into bytes tokens joins deep wide commas merged large".split(),
)
def test_other_files_are_refused(tmp_path: Path, queries: str | bytes, message: str):
    run = limited(tmp_path, queries)
    (error,) = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "draft_input_not_admitted")
    assert message in error["message"], error["message"]
    assert not (tmp_path / "new.pietto").exists()


def test_a_carriage_return_in_a_comment_hides_no_column(tmp_path: Path):
    """PostgreSQL and DuckDB end the comment there. The parser does so for PostgreSQL alone."""
    query = "SELECT note FROM sale -- all\rWHERE total > 1"
    read = {"Sale": ["note", "total"]}
    assert drafted(tmp_path / "a", query)[0] == read
    run = limited(tmp_path / "b", query, dialect="duckdb")
    (error,) = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "draft_input_not_admitted")
    assert "at line 1: DuckDB ends the comment at a carriage return" in error["message"]
    query = query.replace("\r", "\r\n")
    assert drafted(tmp_path / "c", query, dialect="duckdb")[0] == read


def test_one_run_reads_a_bounded_number_of_columns(tmp_path: Path):
    ddl = "CREATE TABLE t (" + ", ".join(f"c{n} bigint" for n in range(1500)) + ");"
    run = limited(tmp_path, "SELECT * FROM t x, t y, t z;" * 2500, ddl=ddl)
    (error,) = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "draft_input_not_admitted")
    assert "more than 10000000 output columns" in error["message"], error["message"]


@pytest.mark.skipif(sys.platform != "linux", reason="Linux enforces RLIMIT_AS")
def test_queries_are_read_in_a_limited_address_space(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
):
    """The reader asks for a stack of 64 MiB, and the limit counts it whole. A stack that
    takes nearly all the room leaves its thread no heap, and the process ends."""

    def child(*argv: str | Path) -> cli.Run:
        done = subprocess.run(
            [sys.executable, "-c", cli.in_room(75), *argv], capture_output=True
        )
        return cli.Run(done.returncode, done.stdout, done.stderr)

    monkeypatch.setattr(cli, "run", child)
    shapes, _, _ = drafted(tmp_path, f"SELECT total{' + 1' * 1000} FROM sale")
    assert shapes == {"Sale": ["total"]}


def test_queries_need_a_new_module(tmp_path: Path):
    run = limited(tmp_path, "SELECT 1", "--write")
    (error,) = run.json["errors"]
    assert (run.code, error["kind"]) == (2, "usage")
    assert "--module" in error["message"]


@pytest.mark.parametrize("parent", ["person", "Person (ID)", "PERSON (id)"])
@pytest.mark.parametrize("on", ["p.id = s.boss", "p.id = s.boss AND p.age = s.age"])
def test_a_join_of_a_sqlite_foreign_key_is_not_proposed_again(
    tmp_path: Path, parent: str, on: str
):
    """SQLite resolves a parent in any letters, and one without columns by its primary key."""
    ddl = f"""
CREATE TABLE person (id integer PRIMARY KEY, age integer);
CREATE TABLE sale (id integer PRIMARY KEY, boss integer REFERENCES {parent}, age integer);
"""
    queries = f"SELECT s.id FROM sale s JOIN person p ON {on}"
    _, joins, review = drafted(tmp_path, queries, dialect="sqlite", ddl=ddl)
    assert joins == ["child.boss == parent.id"]
    notes = [i["note"] for i in review if i["detail"] == "relationship_unproven"]
    assert len(notes) == 1 and "enforced per connection" in notes[0]


def test_a_join_keeps_the_foreign_key_order_across_inputs(tmp_path: Path):
    child = tmp_path / "child.sql"
    child.write_text(
        "CREATE TABLE item (code INTEGER, zone INTEGER, n INTEGER, "
        'FOREIGN KEY (zone, code) REFERENCES Parts (ZONE, "ITEM CODE"));',
        encoding="utf-8",
    )
    ddl = (
        'CREATE TABLE parts ("Item Code" INTEGER, zone INTEGER, n INTEGER, '
        'PRIMARY KEY (zone, "Item Code"));'
    )
    query = (
        'SELECT i.n FROM item i JOIN parts p ON i.code = p."Item Code" '
        "AND i.zone = p.zone AND i.n = p.n"
    )
    run = limited(
        tmp_path,
        query,
        "--from",
        child,
        "--module",
        "new.pietto",
        dialect="sqlite",
        ddl=ddl,
    )
    assert run.code == 0, run.text
    joins = re.findall(r"^relationship .*: (.*)$", run.json["module"]["source"], re.M)
    assert joins == ["child.zone == parent.zone and child.code == parent.item_code"]
    notes = [
        i["note"] for i in run.json["review"] if i["detail"] == "relationship_unproven"
    ]
    assert len(notes) == 1 and "enforced per connection" in notes[0]
