"""The SQL of the data rules of a file and of a project, `emit-sql --kind check`: what each kind of
rule writes on each target, what the statements count and select on planted tables, and what a
target refuses."""

from __future__ import annotations

from collections.abc import Callable
from contextlib import closing
from datetime import datetime, timedelta
from decimal import Decimal
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys
from typing import Any

import pytest

from _pietto_project_package import _TreePackage, _write_package_tree
import _pietto_sql_check_oracle as oracle
import _pietto_sql_check_project as checked
from _pietto_sql_emission_document import MYSQL_HINT
import _pietto_sql_instants as instants
import _pietto_sql_sqlite as sqlite
import pietto.cli as cli
from pietto.compiler import compile_all_sql, compile_sql

SHAPES = """enum Status: open, shut

shape Order:
    id: Int
    code: Text | None
    weight: Float | None
    order_key = unique(code, weight)

shape Line:
    code: Text | None
    status: Status | None

source orders: Order = {target}.table("orders")

source lines: Line = {target}.table("lines")

relationship OfOrder(l: Line, o: Order):
    l.code == o.code

check has_order:
    from lines
    ensure code is None or any(OfOrder(lines, o) for o in orders)
"""


def _file(tmp_path: Path, target: str, source: str) -> Path:
    path = tmp_path / f"{target}.pietto"
    path.write_text(source.replace("{target}", target), encoding="utf-8")
    return path


def _emit(
    capsys: pytest.CaptureFixture[str], path: Path, target: str, *options: str
) -> tuple[int, str, str]:
    code = cli.main(
        ["emit-sql", str(path), "--dialect", target, "--kind", "check", *options]
    )
    out, err = capsys.readouterr()
    return code, out, err


def _statements(
    capsys: pytest.CaptureFixture[str], path: Path, target: str, *options: str
) -> dict[str, tuple[str, str]]:
    """The count and the rows statement of each rule, by name."""
    code, out, err = _emit(capsys, path, target, "--format", "json", *options)
    assert (code, err) == (0, ""), out
    checks = json.loads(out)["checks"]
    return {check["name"]: (check["sql"], check["rows_sql"]) for check in checks}


def _refusals(
    capsys: pytest.CaptureFixture[str], path: Path, target: str, *options: str
) -> list[str]:
    code, _, err = _emit(capsys, path, target, *options)
    assert code == 1
    return [line.removeprefix(f"{path}:") for line in err.splitlines()]


@pytest.mark.parametrize(
    ("target", "quote", "text", "label", "weight", "zero"),
    [
        (
            "postgres",
            '"',
            'CAST({0} AS text) COLLATE "C"',
            'CAST({0} AS text) COLLATE "C"',
            "{0}",
            " + 0",
        ),
        (
            "mysql",
            "`",
            "{0} COLLATE utf8mb4_0900_bin",
            "{0} COLLATE utf8mb4_0900_bin",
            "CASE WHEN {0} = 0 THEN 0 ELSE {0} END",
            "",
        ),
        ("sqlite", "`", "{0} COLLATE BINARY", "{0} COLLATE BINARY", "{0}", " + 0"),
    ],
)
def test_each_fixed_shape_scans_its_source_and_compares_text_by_code_point(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    quote: str,
    text: str,
    label: str,
    weight: str,
    zero: str,
) -> None:
    code, sql, err = _emit(capsys, _file(tmp_path, target, SHAPES), target)
    assert (code, err) == (0, "")
    key, value = text.format('"s"."code"'), weight.format('"s"."weight"')
    repeated = f"""SELECT
    {key} AS "code",
    {value}{zero} AS "weight",
    COUNT(*) AS "rows"
FROM "orders" AS "s"
WHERE "s"."code" IS NOT NULL AND "s"."weight" IS NOT NULL
GROUP BY
    {key},
    {value}
HAVING COUNT(*) > 1"""
    absent = 'FROM "orders" AS "s"\nWHERE "s"."id" IS NULL'
    unknown = f"""FROM "lines" AS "s"
WHERE "s"."status" IS NOT NULL AND {label.format('"s"."status"')} NOT IN ('open', 'shut')"""
    orphan = f"""FROM "lines" AS "s"
WHERE "s"."code" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM "orders" AS "q" WHERE \
{text.format('"q"."code"')} = {key})"""
    order = (
        '    "s"."id" AS "id",\n    "s"."code" AS "code",\n    "s"."weight" AS "weight"'
    )
    line = '    "s"."code" AS "code",\n    "s"."status" AS "status"'
    count = 'SELECT COUNT(*) AS "violations"'
    expected = f"""-- not_null orders.id.not_null
{count}
{absent};

-- not_null orders.id.not_null rows
SELECT
{order}
{absent};

-- unique orders.order_key
{count}
FROM (
{repeated}
) AS "d";

-- unique orders.order_key rows
{repeated};

-- enum lines.status.enum.Status
{count}
{unknown};

-- enum lines.status.enum.Status rows
SELECT
{line}
{unknown};

-- check has_order
{count}
{orphan};

-- check has_order rows
SELECT
{line}
{orphan};
"""
    if target == "mysql":
        # Each statement pins its switches, and the rows that one counts are not a statement.
        expected = re.sub(
            "(?m)^SELECT(?=( |$))", f"SELECT {MYSQL_HINT}", expected
        ).replace(f"FROM (\nSELECT {MYSQL_HINT}", "FROM (\nSELECT")
        # The groups of a key are sorted.
        expected = re.sub(
            '(?m)^(SELECT.*)(?=\\n    "s"\\S* COLLATE)', r"\1 SQL_BIG_RESULT", expected
        )
    # `"C"` is the name of PostgreSQL's collation.
    assert sql == (expected if target == "postgres" else expected.replace('"', quote))


QUERIES = """type Small = Int ensure self < 10

shape Line:
    code: Text | None
    amount: Small | None
    cheap = check(amount < 5)

source lines: Line = postgres.table("lines")

check late:
    from lines
    select:
        code
        place = row_number() window(partition by code order by amount)
    ensure place == 1

check positive:
    from lines
    where code != "x"
    select:
        code
        amount
        running = sum(amount) window(partition by code order by amount)
    ensure amount > 0

check few:
    from lines
    group by code
    ensure count() < 3 and max(amount) > 1

check total:
    from lines
    where amount > 0
    select n = count()
    ensure n > 1
"""


def test_other_rules_are_queries_that_keep_what_is_not_true(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A violation is a row or a group where the condition is false or None: a filter of a scan, a
    test after a window that the condition reads, a test beside a window that it does not read, and
    a test of a group's outputs."""
    found = _statements(capsys, _file(tmp_path, "postgres", QUERIES), "postgres")
    fields = """SELECT
    "lines"."code" AS "code",
    "lines"."amount" AS "amount"
FROM "lines" AS "lines"
WHERE """
    rows = {
        "lines.amount.type.Small": fields
        + 'NOT COALESCE((("lines"."amount" IS NULL) OR ("lines"."amount" < 10)), FALSE)',
        "lines.cheap": fields + 'NOT COALESCE(("lines"."amount" < 5), FALSE)',
        "late": """SELECT
    "code",
    "place"
FROM (
SELECT
    "code" AS "code",
    ROW_NUMBER() OVER (PARTITION BY "code" ORDER BY "amount" ASC) AS "place"
FROM "lines"
) AS "__pietto_qualify"
WHERE
    NOT COALESCE(("place" = 1), FALSE)""",
        # A filter in the first WHERE would take rows from the running sum.
        "positive": """WITH "check body" AS (
SELECT
    "code" AS "code",
    "amount" AS "amount",
    COALESCE(CAST(SUM(CAST("amount" AS pg_catalog.int8)) OVER (PARTITION BY "code" ORDER BY "amount" ASC) AS pg_catalog.int8), 0) AS "running",
    "amount" > 0 AS "ensure test"
FROM "lines"
WHERE "code" <> 'x'
)
SELECT
    "code" AS "code",
    "amount" AS "amount",
    "running" AS "running"
FROM "check body"
WHERE NOT COALESCE("ensure test", FALSE)""",
        "few": """WITH "check body" AS (
SELECT
    "code" AS "code",
    COUNT(*) AS "ensure value 1",
    MAX("amount") AS "ensure value 2"
FROM "lines"
GROUP BY
    "code"
)
SELECT
    "code" AS "code",
    "ensure value 1" AS "ensure value 1",
    "ensure value 2" AS "ensure value 2"
FROM "check body"
WHERE NOT COALESCE((("ensure value 1" < 3) AND ("ensure value 2" > 1)), FALSE)""",
        "total": """WITH "check body" AS (
SELECT
    COUNT(*) AS "n"
FROM "lines"
WHERE "amount" > 0
)
SELECT
    "n" AS "n"
FROM "check body"
WHERE NOT COALESCE(("n" > 1), FALSE)""",
    }
    assert found == {
        name: (f'SELECT COUNT(*) AS "violations"\nFROM (\n{sql}\n) AS "d"', sql)
        for name, sql in rows.items()
    }


def test_sqlite_counts_and_selects_what_the_oracle_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Over tables with NULLs, duplicates, orphans, a zero of either sign and texts that a NOCASE
    column takes as equal, every rule, JOINs, windows and lets included, gives the oracle's
    violations, and each has some."""
    source = f"{oracle.MODEL}{oracle.WIDER}".replace("{table}", "sqlite.table")
    code, out, err = _emit(
        capsys, _file(tmp_path, "sqlite", source), "sqlite", "--format", "json"
    )
    assert (code, err) == (0, ""), out
    checks = json.loads(out)["checks"]
    planted: set[str] = set()
    with sqlite3.connect(":memory:") as database:
        database.executescript(oracle.SQLITE_DDL)
        for seed in range(200):
            data = oracle.plant(database, seed)
            expected = oracle.violations(data, True)
            assert (
                oracle.differences(
                    checks,
                    expected,
                    lambda check, member: database.execute(
                        str(check[member])
                    ).fetchall(),
                )
                == []
            ), seed
            planted |= {name for name, rows in expected.items() if rows}
    assert planted == {check["name"] for check in checks}


def test_the_postgres_statements_count_and_select_what_the_oracle_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The PostgreSQL statements of the same rules, whose SQL SQLite
    runs in process, once it has a collation of the name `C` and the types no schema; and MySQL
    emits the same rules."""
    source = f"{oracle.MODEL}{oracle.WIDER}"
    code, out, err = _emit(
        capsys,
        _file(tmp_path, "mysql", source.replace("{table}", "mysql.table")),
        "mysql",
    )
    assert (code, err) == (0, ""), out
    path = _file(tmp_path, "postgres", source.replace("{table}", "postgres.table"))
    code, out, err = _emit(capsys, path, "postgres", "--format", "json")
    assert (code, err) == (0, ""), out
    checks = json.loads(out.replace("pg_catalog.", ""))["checks"]
    planted: set[str] = set()
    with sqlite3.connect(":memory:") as database:
        database.create_collation(
            "C", lambda left, right: (left > right) - (left < right)
        )
        database.executescript(oracle.SQLITE_DDL)
        for seed in range(100):
            data = oracle.plant(database, seed)
            assert (
                oracle.differences(
                    checks,
                    oracle.violations(data, True),
                    lambda check, member: database.execute(
                        str(check[member])
                    ).fetchall(),
                )
                == []
            ), seed
            planted |= {
                name for name, rows in oracle.violations(data, True).items() if rows
            }
    assert planted == {check["name"] for check in checks}


def test_a_rule_that_the_target_cannot_state_is_refused_where_it_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """One refusal for each such rule, beside the SQL of the others; `--name` selects one rule."""
    source = f"""{QUERIES}
check typical:
    from lines
    group by code
    ensure median(amount) < 5

check near:
    from lines
    select:
        code
        most = max(amount) window(order by amount range between 1 preceding and current row)
    ensure most == 1
"""
    path = _file(tmp_path, "sqlite", source.replace("postgres.table", "sqlite.table"))
    assert _refusals(capsys, path, "sqlite") == [
        "37:1 PIE-B1000 error: SQLite SQL emission refuses check rule typical. "
        "SQLite single-file SQL has no aggregate median yet",
        "42:1 PIE-B1000 error: SQLite SQL emission refuses check rule near. "
        "SQLite single-file SQL has no window frame of `range` with an offset yet",
    ]
    code, sql, err = _emit(capsys, path, "sqlite", "--name", "lines.cheap")
    assert (code, err) == (0, "")
    assert sql.startswith(
        "-- shape_check lines.cheap\nSELECT COUNT(*) AS `violations`\n"
    )
    assert sql.count(";\n") == 2


def test_a_check_beside_a_float_window_runs_on_sqlite(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    source = """shape Line:
    code: Text
    weight: Float | None

source lines: Line = {target}.table("lines")

check light:
    from lines
    select:
        code
        weight
        running = sum(weight) window(partition by code order by weight)
    ensure weight < 2.0

check spelled:
    from lines
    select Code = weight, code
    ensure weight < 2.0
"""
    statements = _statements(capsys, _file(tmp_path, "sqlite", source), "sqlite")
    count, rows = statements["light"]
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE lines (code TEXT NOT NULL, weight REAL) STRICT")
        database.executemany(
            "INSERT INTO lines VALUES (?, ?)", [("a", 1.5), ("a", 2.5), ("b", None)]
        )
        assert database.execute(count).fetchall() == [(2,)]
        assert sorted(database.execute(rows).fetchall()) == [
            ("a", 2.5, 4.0),
            ("b", None, 0.0),
        ]
        # Without a derived table no SQL reads an output, so its letter case is free.
        count, rows = statements["spelled"]
        assert database.execute(count).fetchall() == [(2,)]
        assert sorted(database.execute(rows).fetchall(), key=str) == [
            (2.5, "a"),
            (None, "b"),
        ]


def test_a_check_pins_what_a_mysql_query_of_its_rows_pins(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The setting of a window that adds up Float values stands beside the switches of every
    statement, once in both statements."""
    source = """shape Line:
    code: Int
    weight: Float

source lines: Line = {target}.table("lines")

table first:
    from lines
    select:
        code
        running = avg(weight) window(order by code)
    order by code
    limit 3

check light:
    from lines
    let f = first
    full join f on f.code == lines.code
    select:
        a = lines.code
        b = f.running
    ensure b < 2.0

check plain:
    from lines
    select code
    ensure code < 2
"""
    checks = _statements(capsys, _file(tmp_path, "mysql", source), "mysql")
    both = MYSQL_HINT.replace(" */", " SET_VAR(windowing_use_high_precision=ON) */")
    for name, hint in (("light", both), ("plain", MYSQL_HINT)):
        for sql in checks[name]:
            assert (sql.count("/*+"), sql.count(hint)) == (1, 1), sql


def test_a_mysql_check_rechecks_stored_constants_when_it_writes_texts_apart(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A check of the missing rows reads the same tables as the preceding comparison."""
    joined = (
        "    from rows\n    left join m on m.id == rows.a\n"
        "    left join o on o.id == rows.b\n"
    )
    path = _file(
        tmp_path,
        "mysql",
        "shape Row:\n    id: Int\n    a: Int\n    b: Int\n"
        'source rows: Row = mysql.table("rows")\n'
        'table m:\n    from rows\n    select id, v = "a"\n'
        'table o:\n    from rows\n    select id, v = "A"\n'
        f"check equal:\n{joined}    ensure m.v == o.v\n"
        f"check missing:\n{joined}"
        "    where m.v is None or o.v is None\n    ensure rows.id == 1\n",
    )
    for sql in _statements(capsys, path, "mysql")["missing"]:
        assert sql.count("JSON_VALUE(") == 2
        assert sql.count("LIMIT 18446744073709551615") == 2, sql


def test_a_mysql_rule_writes_the_texts_apart_that_a_connection_takes_for_one(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A rule reads `kinds` with the texts of its own statement, whatever another rule wrote."""
    path = _file(
        tmp_path,
        "mysql",
        SHAPES
        + """
query kinds:
    from orders
    select code, kind = "open" if weight > 1.0 else "shut"

check either_open:
    from kinds
    ensure kind == "open" or kind == "Open"

check known_kind:
    from kinds
    ensure kind in ("open", "Shut")
""",
    )

    statements = _statements(capsys, path, "mysql")

    for sql in statements["either_open"]:
        assert """'["Open", 3]'""" in sql and "THEN 'open'" not in sql, sql
    for sql in statements["known_kind"]:
        assert "THEN 'open' ELSE 'shut'" in sql and "JSON_VALUE" not in sql, sql


@pytest.mark.parametrize(
    ("target", "source", "refusal"),
    [
        (
            "sqlite",
            "LIMIT: Int = 3\n\nshape T:\n    a: Int | None\n    ok = check(a > LIMIT)\n\n"
            'source t: T = {target}.table("t")\n',
            "5:5 PIE-B1000 error: SQLite SQL emission refuses shape_check rule t.ok. SQLite "
            "single-file SQL reads no top-level constant yet, and this file declares constant "
            "LIMIT",
        ),
        (
            "sqlite",
            "shape T:\n    code: UUID | None\n    key = unique(code)\n\n"
            'source t: T = {target}.table("t")\n',
            "3:5 PIE-B1000 error: SQLite SQL emission refuses unique rule t.key. SQLite "
            "single-file SQL has no key of field code of type UUID yet",
        ),
        (
            "mysql",
            'shape T:\n    a: Int | None\n\nsource t: T = {target}.table("t")\n'
            "\ncheck c:\n    from t\n    select a, A = a + 1\n    ensure a > 0\n",
            "6:1 PIE-B1000 error: MySQL SQL emission refuses check rule c. MySQL reads the "
            "outputs a and A of a derived table as one name; rename one of them",
        ),
        (
            "sqlite",
            'shape T:\n    a: Int\n    w: Float\n\nsource t: T = {target}.table("t")\n'
            "\ncheck c:\n    from t\n    select:\n        a\n"
            "        Mean = avg(w) window(partition by a)\n        mean = sum(w) window()\n"
            "    ensure a > 0\n",
            "7:1 PIE-B1000 error: SQLite SQL emission refuses check rule c. SQLite reads the "
            "outputs Mean and mean of a derived table as one name; rename one of them",
        ),
        (
            "sqlite",
            'shape T:\n    a: Int\n\nsource t: T = {target}.table("t")\n'
            "\ncheck c:\n    from t\n    group by a\n"
            "    select a, Total = sum(a), total = count()\n    ensure total > 1\n",
            "6:1 PIE-B1000 error: SQLite SQL emission refuses check rule c. SQLite reads the "
            "outputs Total and total of a derived table as one name; rename one of them",
        ),
        (
            "postgres",
            "type Small = Int ensure self < other\n\nshape T:\n    a: Small | None\n"
            '    other: Int | None\n\nsource t: T = {target}.table("t")\n',
            "1:32 PIE-S2102 error: Unknown field: other; the `ensure` of type Small reads only "
            "`self` and constants",
        ),
    ],
)
def test_a_rule_outside_the_targets_sql_names_its_limit(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    source: str,
    refusal: str,
) -> None:
    assert _refusals(capsys, _file(tmp_path, target, source), target) == [refusal]


def test_a_mysql_check_over_a_chain_has_the_limits_of_a_query(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL 8.4.13 answers both statements of the rule over ten steps with error 4169, and
    those over nine with rows."""
    steps = "".join(
        f"table t{n}:\n    from t{n - 1}\n    let b = t{n - 1}\n"
        f"    inner join b on t{n - 1}.id == b.id\n    select id = t{n - 1}.id, v = b.v\n\n"
        for n in range(1, 11)
    )
    source = (
        "shape T:\n    id: Int\n    v: Int | None\n    t_id = unique(id)\n\n"
        'source rows: T = mysql.table("t")\n\n'
        "table t0:\n    from rows\n    select id, v\n\n" + steps
    )
    rule = "check c{0}:\n    from t{0}\n    ensure v is None or v > -5\n\n"
    assert _statements(
        capsys, _file(tmp_path, "mysql", source + rule.format(9)), "mysql"
    )
    path = _file(tmp_path, "mysql", source + rule.format(10))
    (refusal,) = _refusals(capsys, path, "mysql")
    assert "MySQL SQL emission refuses check rule c10. " in refusal
    assert "and here more than 1024 times, the most that it takes" in refusal


def test_a_mysql_check_over_a_chain_of_extremes_nests_as_a_query_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL takes 64 SELECTs inside one another. Those around several `min` and `max` calls of one
    window are left out where a rule fits only without them."""
    for length, formed in ((31, 2 * 31), (32, 0), (62, 0)):
        steps = "".join(
            f"table t{n}:\n    from {'rows' if n == 0 else f't{n - 1}'}\n"
            "    let w = window(order by day)\n    select:\n        day\n"
            "        low = min(low) window w\n        high = max(high) window w\n\n"
            for n in range(length)
        )
        source = (
            "shape T:\n    day: Date\n    low: Int\n    high: Int\n\n"
            'source rows: T = mysql.table("t")\n\n' + steps
        )
        rule = f"check ordered:\n    from t{length - 1}\n    ensure low <= high\n"
        (root := tmp_path / str(length)).mkdir()
        path = _file(root, "mysql", source + rule)
        found = _statements(capsys, path, "mysql", "--name", "ordered")
        assert "".join(found["ordered"]).count("RANK()") == formed


def test_a_mysql_check_refuses_the_decimals_that_a_query_refuses(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """MySQL has no type of more than 30 decimal places (ERROR 1425), and an operation past nine
    words of nine digits drops some without an error; the other rules are still written."""
    past = "0.0000000000000000000000000000001"
    most = "MySQL holds at most 30 decimal places: "
    first = "round an operand first, round(x, n), such as round(a * b, 12) * c"
    rules = {
        "Decimal(id, 38, 31) > 0": f"{most}this `Decimal(...)` needs 31; write at most 30",
        f"coalesce(price, {past}) > 0": f"{most}this `coalesce` needs 31; "
        "round a value first, round(x, n)",
        "fine * fine > 1": f"{most}this `*` needs 32; {first}",
        "wide * wide * wide > 1": "MySQL computes Decimals in nine words of nine digits and "
        f"loses decimal places without an error past them: this `*` needs 10; {first}",
        f"(price > {past}) == flag": f"{most}a number of this comparison has 31",
        "quantile(fine, 0.0000000000000001) > 1": "Invalid arguments for aggregate quantile: "
        "q 0.0000000000000001 adds 16 decimal places to Decimal(30, 16); MySQL holds at most "
        "30: write fewer digits in q, convert the argument with Float(...), or select round(x, n) "
        "with fewer decimal places in an earlier query",
        "round(fine, 10) * fine > 1": None,
        # A number has the places that it is written with, and the `round` a type of 3.
        f"round(price / {past}, 3) > 0": None,
    }
    source = (
        "shape T:\n    id: Int | None\n    price: Decimal(10, 2) | None\n"
        "    fine: Decimal(30, 16) | None\n    wide: Decimal(38, 9) | None\n"
        '    flag: Bool | None\n\nsource t: T = {target}.table("t")\n'
    )
    for n, test in enumerate(rules):
        group = "    group by id\n    select id\n" if "quantile" in test else ""
        source += f"\ncheck c{n}:\n    from t\n{group}    ensure {test}\n"
    code, out, err = _emit(capsys, _file(tmp_path, "mysql", source), "mysql")
    assert code == 1
    assert [line.partition(" error: ")[2] for line in err.splitlines()] == [
        f"MySQL SQL emission refuses check rule c{n}. {refusal}"
        for n, refusal in enumerate(rules.values())
        if refusal
    ]
    assert re.findall("^-- check (\\S+)$", out, re.MULTILINE) == ["c6", "c7"]
    written = _statements(capsys, _file(tmp_path, "postgres", source), "postgres")
    assert list(written) == [f"c{n}" for n in range(len(rules))]


@pytest.mark.parametrize("target", ["postgres", "mysql", "sqlite"])
def test_a_files_values_have_no_rules_and_leave_those_of_its_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """`check` holds the literals of a VALUES body to their types, so no stored row is behind
    them, and a query that reads them relies on the rules of the sources only."""
    path = _file(
        tmp_path,
        target,
        """shape S:
    k: Int
    v: Int | None

source s: S = {target}.table("t")

table codes:
    values(k: Int, n: Text):
        1, "a"
        2, "b"

query q:
    let w:
        values(k: Int, n: Text):
            1, "a"
    from s
    inner join w on w.k == s.k
    inner join codes on codes.k == w.k
    select:
        k = s.k
        n = w.n
        m = codes.n

query only:
    from codes
    select k

check positive:
    from s
    ensure v > 0

check known:
    from codes
    ensure k > 0
""",
    )
    found = _statements(capsys, path, target)
    assert list(found) == ["s.k.not_null", "positive", "known"]
    assert all("values" not in rule for rule in found)
    for name, rules in (("q", ["s.k.not_null"]), ("only", [])):
        code, out, err = _emit(capsys, path, target, "--name", name, "--format", "json")
        assert (code, err) == (0, ""), out
        assert [check["name"] for check in json.loads(out)["checks"]] == rules


def test_an_output_named_as_a_let_or_a_long_name_keeps_the_rule_on_every_target(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A group key that is a `let` keeps its name, and no statement holds the name of its rule."""
    long = "a_name_of_forty_bytes_that_a_target_keeps"
    source = f"""type {long}_type = Text ensure self != ""

shape Line:
    {long}: {long}_type | None
    amount: Int | None

source {long}: Line = {{target}}.table("lines")

check {long}_{long}:
    from {long}
    let k = amount
    group by k
    ensure count() == 1
"""
    for target in ("postgres", "mysql", "sqlite"):
        found = _statements(capsys, _file(tmp_path, target, source), target)
        assert list(found) == [f"{long}.{long}.type.{long}_type", f"{long}_{long}"]
        for name, (count, rows) in found.items():
            assert name not in count + rows
        _, keys = found[f"{long}_{long}"]
        assert keys.replace("`", '"').count(' AS "k"') == 2


def test_a_join_without_a_select_names_no_output_that_a_target_cuts(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    field = "international_postal_code"
    source = f"""shape Address:
    id: Int
    {field}: Text | None

source customer_shipping_addresses_history_v2: Address = {{target}}.table("a")

source orders: Address = {{target}}.table("b")

check same_code:
    from orders
    let c = customer_shipping_addresses_history_v2
    inner join c on orders.id == c.id
    inner join customer_shipping_addresses_history_v2 on orders.id == customer_shipping_addresses_history_v2.id
    ensure orders.{field} == c.{field}
"""
    for target, quote in (("postgres", '"'), ("mysql", "`")):
        path = _file(tmp_path, target, source)
        _, rows = _statements(capsys, path, target)["same_code"]
        names = [
            line.rsplit(" AS ", 1)[1].rstrip(",").strip(quote)
            for line in rows.split("\nFROM ", 1)[0].splitlines()[1:]
        ]
        assert names == [
            "orders.id",
            f"orders.{field}",
            "c.id",
            f"c.{field}",
            "customer_shipping_addresses_history_v2.id",
            "output 6",
        ]


def test_the_rules_of_a_wide_file_are_emitted_in_batches(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """As many rules times fields as several analyses hold: each rule has its own statements, in
    catalog order, as `--name` writes them."""
    fields = [f"f{index}" for index in range(250)]
    source = (
        "type Pos = Int ensure self > 0\n\nshape S:\n"
        + "".join(f"    {field}: Pos | None\n" for field in fields)
        + '\nsource s: S = {target}.table("s")\n'
    )
    path = _file(tmp_path, "postgres", source)
    found = _statements(capsys, path, "postgres")
    assert list(found) == [f"s.{field}.type.Pos" for field in fields]
    selected = ",\n".join(f'    "s"."{field}" AS "{field}"' for field in fields)
    for field, (count, rows) in zip(fields, found.values(), strict=True):
        assert rows == (
            f'SELECT\n{selected}\nFROM "s" AS "s"\nWHERE NOT COALESCE('
            f'(("s"."{field}" IS NULL) OR ("s"."{field}" > 0)), FALSE)'
        )
        assert count == f'SELECT COUNT(*) AS "violations"\nFROM (\n{rows}\n) AS "d"'


Query = Callable[[dict[str, Any], str], list[tuple[object, ...]]]


def _project_checks(root: Path, target: str) -> tuple[dict[str, Any], dict[str, str]]:
    """The one check of each verified rule of a project, by name, and the detail of each other."""
    emitted = compile_all_sql(
        root,
        kind="check",
        dialect=target,
        emission_contract="contract.json",
    )
    batch = json.loads(emitted.document)
    assert batch["failure"] is None, batch
    verified, refused = {}, {}
    for item in batch["items"]:
        document, name = item["document"], item["owner"]["name"]
        if document["status"] == "VERIFIED":
            (verified[name],) = document["checks"]
        else:
            refused[name] = document["blockers"][0]["subject"]["detail"]
    status = "BLOCKED" if refused else "VERIFIED"
    assert (emitted.status, batch["status"]) == (status, status)
    return verified, refused


def _duckdb_query(database: Any) -> Query:
    """A query of a statement over the views `pietto_arrow_N` of the sources that its check lists,
    whose columns take one number after the other."""

    def query(check: dict[str, Any], member: str) -> list[tuple[object, ...]]:
        first = 0
        for position, source in enumerate(
            check["sources" if member == "sql" else "rows_sources"]
        ):
            table = source["relation"]["name"]
            columns = [
                row[0] for row in database.execute(f"DESCRIBE main.{table}").fetchall()
            ]
            renamed = ", ".join(
                f'"{column}" AS "c{first + at}"' for at, column in enumerate(columns)
            )
            database.execute(
                f"CREATE OR REPLACE TEMP VIEW pietto_arrow_{position} AS "
                f"SELECT {renamed} FROM main.{table}"
            )
            first += len(columns)
        return [
            tuple(str(value) if hasattr(value, "isoformat") else value for value in row)
            for row in database.execute(check[member]).fetchall()
        ]

    return query


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_projects_rules_count_and_select_what_the_oracle_does(
    tmp_path: Path, target: str
) -> None:
    """Over 200 seeded pairs of tables each verified rule of the two modules, a declared one or
    one of a shape, a type or a contract's domain, gives the oracle's violations."""
    checks, refused = _project_checks(checked.project(tmp_path, target), target)
    assert refused == {}
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        database.executescript(oracle.SQLITE_DDL.replace(" kind ", " c_kind "))
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        ddl = re.sub("COLLATE NOCASE", "", oracle.SQLITE_DDL)
        ddl = re.sub("INTEGER", "BIGINT", ddl).replace("born TEXT", "born DATE")
        database.execute(ddl.replace("REAL", "DOUBLE"))
        query = _duckdb_query(database)
    planted: set[str] = set()
    for seed in range(200):
        data = oracle.tables(seed)
        for table, rows in data.items():
            database.execute(f"DELETE FROM {table}")
            for row in rows:
                places = ", ".join("?" * len(row))
                database.execute(
                    f"INSERT INTO {table} VALUES ({places})", [*row.values()]
                )
        expected = {
            name: rows
            for name, rows in checked.violations(target, data).items()
            if name not in refused
        }
        wrong = oracle.differences([*checks.values()], expected, query)
        assert wrong == [], seed
        planted |= {name for name, rows in expected.items() if rows}
    never = {name for name in checks if name.endswith(".domain")}
    assert planted == set(checks) - never | {
        "children.age.domain",
        "children.amount.domain",
    }


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_domain_rule_finds_each_value_that_the_storage_holds_outside_the_domain(
    tmp_path: Path, target: str
) -> None:
    checks, refused = _project_checks(checked.domains(tmp_path, target), target)
    # DuckDB's JSON test takes texts that are no JSON, such as `NaN`.
    unproven = {"boxed_json.value.domain": "check_condition_not_admitted"}
    assert refused == (unproven if target == "duckdb" else {})
    tables = checked.domain_tables(target)
    # Any column of a SQLite table can hold a value of another type.
    fields = ("id", "value") if target == "sqlite" else ("value",)
    assert {name for name in checks if name.endswith(".domain")} == {
        f"{table}.{field}.domain" for table in tables for field in fields
    }
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        query = _duckdb_query(database)
    for table, (statements, outside) in tables.items():
        for statement in statements:
            database.execute(statement)
        check = checks[f"{table}.value.domain"]
        assert query(check, "sql") == [(len(outside),)], table
        assert {row[0] for row in query(check, "rows_sql")} == outside, table


def test_the_domain_rule_of_a_mysql_integer_starts_from_its_type(
    tmp_path: Path,
) -> None:
    """A BIGINT UNSIGNED holds more than an Int, and MySQL reads 24 beside a YEAR as 2024."""
    stated = {
        "code": ("my_uint", 0, 2**32 - 1),
        "level": ("my_utinyint", 1, 255),
        "owner": ("my_ubigint", 0, 2**63 - 1),
        "made": ("my_year", 1901, 2155),
    }
    shape = "".join(f"    {name}: Int\n" for name in stated)
    entry = checked.source(
        "mysql", "main.pietto", "stock", dict.fromkeys(stated, "Int")
    )
    for field, (kind, least, most) in zip(
        entry["fields"], stated.values(), strict=True
    ):
        field["representation"]["storage"] = {"kind": kind}
        whole = {"kind": "int_range", "min": str(least), "max": str(most)}
        field["representation"]["domain"] = whole
    main = f'shape Stock:\n{shape}\nsource stock: Stock = mysql.table("stock")\n'
    root = checked.write(
        tmp_path / "p", {"main.pietto": main}, checked.contract("mysql", entry)
    )
    checks, _ = _project_checks(root, "mysql")
    found = {
        name.split(".")[1]: check["sql"].partition(" WHERE ")[2]
        for name, check in checks.items()
        if name.endswith(".domain")
    }
    assert found == {
        "level": "`s`.`level` IS NOT NULL AND (`s`.`level` < 1)",
        "owner": "`s`.`owner` IS NOT NULL AND (`s`.`owner` > 9223372036854775807)",
        "made": "`s`.`made` IS NOT NULL AND (CAST(`s`.`made` AS SIGNED) < 1901)",
    }


_FIRST, _LAST = "1000-01-01 00:00:00", "9999-12-31 23:59:59.499999"


@pytest.mark.parametrize(
    ("target", "storage", "column", "values"),
    [
        (
            "duckdb",
            0,
            "TIMESTAMPTZ",
            (
                (f"'{_FIRST}+00'", True),
                (f"'{_LAST}+00'", True),
                ("'0999-12-31 23:59:59.999999+00'", False),
                ("'9999-12-31 23:59:59.5+00'", False),
                ("'infinity'", False),
            ),
        ),
        (
            "sqlite",
            0,
            "TEXT",
            (
                (f"'{_FIRST}.000000'", True),
                (f"'{_LAST}'", True),
                (f"'{_FIRST}'", False),
                ("'2024-02-30 00:00:00.000000'", False),
                ("'2024-02-29T00:00:00.000000'", False),
                ("'9999-12-31 23:59:59.500000'", False),
            ),
        ),
        (
            "sqlite",
            1,
            "INTEGER",
            (
                ("-30610224000000000", True),
                ("253402300799499999", True),
                ("-30610224000000001", False),
                ("253402300799500000", False),
            ),
        ),
    ],
)
def test_the_domain_rule_of_an_instant_finds_each_value_outside_its_range(
    tmp_path: Path,
    target: str,
    storage: int,
    column: str,
    values: tuple[tuple[str, bool], ...],
) -> None:
    root = tmp_path / "project"
    instants.project(root, target, "    from rows\n    select id\n", instant=storage)
    check = _project_checks(root, target)[0]["rows.at.domain"]
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        database.execute("SET TimeZone = 'America/New_York'")
        query = _duckdb_query(database)
    database.execute(
        f'CREATE TABLE rows (id INTEGER, "at" {column}, bt {column}, ts TEXT, n INTEGER, m INTEGER)'
    )
    for at, (value, _) in enumerate(values):
        database.execute(f'INSERT INTO rows (id, "at") VALUES ({at}, {value})')
    outside = {at for at, (_, inside) in enumerate(values) if not inside}
    assert query(check, "sql") == [(len(outside),)]
    assert {row[0] for row in query(check, "rows_sql")} == outside


@pytest.mark.parametrize(
    ("target", "storage", "ends"),
    [
        ("postgres", 0, [f"TIMESTAMPTZ '{end}+00'" for end in (_FIRST, _LAST)]),
        ("mysql", 0, [f"TIMESTAMP '{end}'" for end in (_FIRST, _LAST)]),
        # The type itself ends in 1970 and 2038.
        ("mysql", 1, []),
    ],
)
def test_the_domain_rule_of_an_instant_names_utc_on_a_server(
    tmp_path: Path, target: str, storage: int, ends: list[str]
) -> None:
    environment = (instants.ZONE,) if storage == 1 else ()
    query = "    from rows\n    select id\n"
    instants.project(tmp_path, target, query, instant=storage, environment=environment)
    checks = _project_checks(tmp_path, target)[0]
    (check,) = (c for name, c in checks.items() if name.endswith(".at.domain"))
    assert re.findall(r"TIMESTAMP(?:TZ)? '[^']*'", check["sql"]) == ends
    if target == "mysql":  # `IS NULL` is true for the zero date of a NOT NULL column.
        (null,) = (c for name, c in checks.items() if name.endswith(".at.not_null"))
        assert null["sql"].endswith("<=> NULL")


@pytest.mark.parametrize(
    ("target", "storage", "most", "tested"),
    [
        ("postgres", {"kind": "pg_text"}, 40, True),
        ("postgres", {"kind": "pg_text"}, 2**30 - 1, False),
        ("postgres", {"kind": "pg_varchar", "length": 40}, 39, True),
        ("postgres", {"kind": "pg_varchar", "length": 40}, 40, False),
        ("postgres", {"kind": "pg_varchar", "length": None}, 40, True),
        ("postgres", {"kind": "pg_varchar", "length": None}, 2**30 - 1, False),
        ("postgres", {"kind": "pg_char", "length": 40}, 39, True),
        ("postgres", {"kind": "pg_char", "length": 40}, 40, False),
        ("mysql", {"kind": "my_varchar", "length": 40}, 39, True),
        ("mysql", {"kind": "my_varchar", "length": 40}, 40, False),
        ("mysql", {"kind": "my_char", "length": 40}, 39, True),
        ("mysql", {"kind": "my_char", "length": 40}, 40, False),
        # Its length is in bytes.
        ("mysql", {"kind": "my_text", "length": 65535}, 16383, True),
        ("mysql", {"kind": "my_text", "length": 65535}, 65535, False),
    ],
)
def test_the_domain_rule_of_a_text_counts_where_its_column_holds_more(
    tmp_path: Path, target: str, storage: dict[str, Any], most: int, tested: bool
) -> None:
    """`char(n)` compares no trailing space, and CHAR_LENGTH counts none."""
    document = checked.contract(
        target,
        checked.source(
            target,
            "main.pietto",
            "items",
            {"id": "Int", "code": "Text?"},
            {"code": {"max_characters": most}},
        ),
    )
    document["sources"][0]["fields"][1]["representation"]["storage"] = storage
    text = (
        "shape Item:\n    id: Int\n    code: Text | None\n    code_key = unique(code)\n\n"
        f"source items: Item = {checked.CONNECTORS[target].format('items')}\n"
    )
    root = checked.write(tmp_path / "p", {"main.pietto": text}, document)
    checks, refused = _project_checks(root, target)
    assert refused == {}
    names = {"items.id.not_null", "items.code_key"}
    assert set(checks) == names | ({"items.code.domain"} if tested else set())
    if tested:
        quote = {"postgres": '"', "mysql": "`"}[target]
        for statement in ("sql", "rows_sql"):
            assert re.search(
                rf"CHAR_LENGTH\([^()]*{quote}code{quote}\) > {most}\b",
                checks["items.code.domain"][statement],
            )


@pytest.mark.parametrize(
    ("storage", "column", "values"),
    [
        (
            "sqlite_decimal_integer",
            "INTEGER",
            ((999999, True), (-999999, True), (1000000, False), (-1000000, False)),
        ),
        (
            "sqlite_decimal_real",
            "REAL",
            (
                (9999.99, True),
                (-9999.99, True),
                (1.15, True),
                (-0.0, True),
                (10000.0, False),
                (1.005, False),
                (0.1 + 0.2, False),
                (1e300, False),
                (float("inf"), False),
            ),
        ),
    ],
)
def test_a_decimal_domain_rule_reads_the_storage_that_the_contract_names(
    tmp_path: Path, storage: str, column: str, values: tuple[tuple[object, bool], ...]
) -> None:
    root = checked.domains(tmp_path, "sqlite")
    written = root / "contract.json"
    text = written.read_text("utf-8").replace("sqlite_decimal_text", storage)
    written.write_text(text, "utf-8")
    check = _project_checks(root, "sqlite")[0]["boxed_decimal.value.domain"]
    database = sqlite3.connect(":memory:")
    database.execute(f"CREATE TABLE boxed_decimal (id INTEGER, value {column}) STRICT")
    rows = [*enumerate(value for value, _ in values), (len(values), None)]
    database.executemany("INSERT INTO boxed_decimal VALUES (?, ?)", rows)
    outside = {at for at, (_, inside) in enumerate(values) if not inside}
    assert database.execute(check["sql"]).fetchall() == [(len(outside),)]
    assert {row[0] for row in database.execute(check["rows_sql"])} == outside


@pytest.mark.parametrize("storage", ["integer", "text", "real"])
def test_a_decimal_domain_rule_reads_the_declared_bounds(
    tmp_path: Path, storage: str
) -> None:
    document = sqlite.contract(
        sqlite.source_entry("orders", (("id", "Int", False),)),
    )
    bounds = sqlite.decimal_representation(storage, 6, 2, min="-1.50", max="100.00")
    document["sources"][0]["fields"].append(
        {"ordinal": 1, "name": "price", "column": "price", "representation": bounds}
    )
    module = (
        "shape Order:\n    id: Int\n    price: Decimal(6, 2)\n\n"
        'source orders: Order = sqlite.table("orders")\n'
    )
    root = sqlite.write(tmp_path / "p", module, document, "")
    check = _project_checks(root, "sqlite")[0]["orders.price.domain"]
    values = ("-1.50", "-1.51", "0.00", "100.00", "100.01")
    kept = {
        "integer": [int(Decimal(v).scaleb(2)) for v in values],
        "text": list(values),
        "real": [float(v) for v in values],
    }[storage]
    column = {"integer": "INTEGER", "text": "TEXT", "real": "REAL"}[storage]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute(f"CREATE TABLE orders (id INTEGER, price {column}) STRICT")
        database.executemany("INSERT INTO orders VALUES (?, ?)", enumerate(kept))
        assert database.execute(check["sql"]).fetchall() == [(2,)]
        assert {row[0] for row in database.execute(check["rows_sql"])} == {1, 4}


def test_a_mysql_check_reads_its_values_as_a_query_of_the_file_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Beside a DATE MySQL keeps the time that a bare text holds."""
    path = _file(
        tmp_path,
        "mysql",
        "shape Sale:\n    id: Int\n    day: Date\n\n"
        'source sales: Sale = mysql.table("sales")\n\n'
        "table days:\n    from sales\n    select id, day\n\n"
        "check later:\n    from days\n"
        '    ensure day != "2024-02-01 10:00:00" and day != "2024-02-02"\n',
    )
    for statement in _statements(capsys, path, "mysql")["later"]:
        assert "`day` <> DATE '2024-02-01'" in statement


def test_a_mysql_check_finds_the_rows_of_its_tables_as_a_query_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """By the `!=` of an `Any` under `not` MySQL would test each pair of rows."""
    path = _file(
        tmp_path,
        "mysql",
        "shape Row:\n    id: Int\n    code: Any\n\n"
        'source a: Row = mysql.table("a")\nsource b: Row = mysql.table("b")\n\n'
        "table pairs:\n    from a\n    inner join b on not (a.id != b.code)\n"
        "    select id = a.id\n\n"
        "check positive:\n    from pairs\n    ensure id > 0\n",
    )
    for statement in _statements(capsys, path, "mysql")["positive"]:
        assert " ON (`a`.`id` + 0) = `b`.`code` AND " in statement, statement


def test_each_check_of_a_mysql_file_is_written_as_it_is_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each check computes `top` in a relation of its own, which has one name in the SQL of all."""
    computed = {
        "most": "max(price)",
        "total": "sum(price)",
        "average": "avg(price)",
        "number": "count()",
    }
    path = _file(
        tmp_path,
        "mysql",
        "shape Item:\n    id: Int\n    grp: Int\n    price: Decimal(12, 2)\n"
        "    item_key = unique(id)\n\n"
        'source items: Item = mysql.table("items")\n'
        'source raw = mysql.table("raw")\n\n'
        "check place:\n    from items\n"
        "    select id, top = row_number() window(order by id)\n    ensure top == 1\n\n"
        "check first:\n    from items\n"
        "    select id, top = sum(price) window(order by id)\n    ensure top == 1\n\n"
        "check empty:\n    from items\n    select id, top = None\n"
        "    ensure coalesce(top, id) == 1\n\n"
        "check masked:\n    from raw\n    select id, top = None, m = coalesce(top, id)\n"
        "    ensure m == 1\n\n"
        + "\n".join(
            f"check {name}:\n    from items\n    group by grp\n"
            f"    select grp, top = {value}\n    ensure coalesce(top, grp) == 1\n"
            for name, value in computed.items()
        ),
    )
    statements = _statements(capsys, path, "mysql")
    names = ["place", "first", "empty", "masked", *computed]
    assert set(names) <= set(statements)
    for name in names:
        assert _statements(capsys, path, "mysql", "--name", name) == {
            name: statements[name]
        }
    # Only a rank is never below 1.
    assert "`top` <= 1" in statements["place"][1]
    assert "`top` = 1" in statements["first"][1]
    assert "COALESCE(NULL, `id`) = 1" in statements["empty"][1]
    # A source without a shape: its column `top` is not the output `top`.
    assert "COALESCE(`top`, `id`) = 1" in statements["masked"][1]


def test_a_mysql_references_check_repeats_the_equality_of_two_floats(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The columns may be DECIMALs of other digits, which a hash JOIN of MySQL compares in the
    digits of one of them: 25000000000 is then the 9999999999.99 of a DECIMAL(12,2)."""
    path = _file(
        tmp_path,
        "mysql",
        "shape Price:\n    amount: Float\n    price_key = unique(amount)\n\n"
        "shape Line:\n    id: Int\n    amount: Float\n\n"
        'source prices: Price = mysql.table("prices")\n'
        'source lines: Line = mysql.table("lines")\n\n'
        "relationship Priced(line: Line, price: Price):\n"
        "    line.amount == price.amount\n\n"
        "check has_price:\n    from lines\n"
        "    ensure any(Priced(lines, p) for p in prices)\n",
    )
    q, s = (
        f"CASE WHEN `{a}`.`amount` = 0 THEN 0 ELSE `{a}`.`amount` END" for a in "qs"
    )
    for statement in _statements(capsys, path, "mysql")["has_price"]:
        assert f"WHERE {q} = {s} AND COALESCE({q} = {s}))" in statement


@pytest.mark.parametrize("child", ["integer", "text", "real"])
@pytest.mark.parametrize("parent", ["integer", "text", "real"])
def test_a_references_check_compares_the_values_of_two_decimal_storages(
    tmp_path: Path, child: str, parent: str
) -> None:
    """One number is not one stored value in another storage or at another scale: 5.00 is kept as
    500 at two places and as 5000 at three. The parent's index finds it."""
    module = (
        "shape Line:\n    id: Int\n    a: Decimal(8, 2) | None\n    line_key = unique(id)\n\n"
        "shape Price:\n    p: Decimal(DIGITS)\n    price_key = unique(p)\n\n"
        'source lines: Line = sqlite.table("lines")\n'
        'source prices: Price = sqlite.table("prices")\n\n'
        "relationship Priced(line: Line, price: Price):\n    line.a == price.p\n\n"
        "check priced:\n    from lines\n"
        "    ensure a is None or any(Priced(lines, x) for x in prices)\n"
    )

    def kept(storage: str, value: str, scale: int) -> object:
        exact = Decimal(value)
        assert (whole := exact.scaleb(scale)) == int(whole)
        return {
            "integer": int(whole),
            "text": f"{exact:.{scale}f}",
            "real": float(exact),
        }[storage]

    declared = {"integer": "INTEGER", "text": "TEXT", "real": "REAL"}
    for precision, scale in ((8, 2), (9, 3), (6, 0)):
        entries = [
            sqlite.source_entry(name, fields)
            for name, fields in (("lines", (("id", "Int", False),)), ("prices", ()))
        ]
        for entry, name, kept_as in (
            (entries[0], "a", sqlite.decimal_representation(child, 8, 2, True)),
            (entries[1], "p", sqlite.decimal_representation(parent, precision, scale)),
        ):
            at = len(entry["fields"])
            entry["fields"].append(
                {"ordinal": at, "name": name, "column": name, "representation": kept_as}
            )
        root = sqlite.write(
            tmp_path / str(scale),
            module.replace("DIGITS", f"{precision}, {scale}"),
            sqlite.contract(*entries),
            "",
        )
        checks, refused = _project_checks(root, "sqlite")
        assert refused == {}
        check = checks["priced"]
        assert check["form"] == "references"
        with closing(sqlite3.connect(":memory:")) as database:
            database.execute(
                f"CREATE TABLE lines (id INTEGER, a {declared[child]}) STRICT"
            )
            database.execute(
                f"CREATE TABLE prices (p {declared[parent]} UNIQUE) STRICT"
            )
            # 0.05, 50.00 and 5.01 have no price, though a price is kept as 5 and as 5000, and 5 is
            # 5.01 without its decimal places.
            rows = ("5.00", "-7.00", "0.05", "50.00", None, "5.01", "-0.01")
            database.executemany(
                "INSERT INTO lines VALUES (?, ?)",
                [(i, v and kept(child, v, 2)) for i, v in enumerate(rows)],
            )
            database.executemany(
                "INSERT INTO prices VALUES (?)",
                [(kept(parent, v, scale),) for v in ("5", "-7", "5000", "500", "0")],
            )
            assert database.execute(check["sql"]).fetchall() == [(4,)]
            rows_sql = check["rows_sql"]
            assert {row[0] for row in database.execute(rows_sql)} == {2, 3, 5, 6}
            plan = database.execute(f"EXPLAIN QUERY PLAN {rows_sql}").fetchall()
            assert any("SEARCH q " in step[3] for step in plan), plan


@pytest.mark.parametrize(("kind", "day"), [("Date", "DATE"), ("Timestamp", "DATETIME")])
def test_a_references_check_finds_a_time_by_the_index_of_any_column(
    tmp_path: Path, kind: str, day: str
) -> None:
    """A DATE has NUMERIC affinity, beside which SQLite uses no index of a TEXT."""
    module = (
        f"shape Trip:\n    id: Int\n    day: {kind}\n    trip_key = unique(id)\n\n"
        f"shape Season:\n    day: {kind}\n    season_key = unique(day)\n\n"
        'source trips: Trip = sqlite.table("trips")\n'
        'source seasons: Season = sqlite.table("seasons")\n\n'
        "relationship Within(trip: Trip, season: Season):\n    trip.day == season.day\n\n"
        "check in_season:\n    from trips\n"
        "    ensure any(Within(trips, s) for s in seasons)\n"
    )
    entries = [
        sqlite.source_entry("trips", (("id", "Int", False), ("day", kind, False))),
        sqlite.source_entry("seasons", (("day", kind, False),)),
    ]
    root = sqlite.write(tmp_path / "p", module, sqlite.contract(*entries), "")
    checks, refused = _project_checks(root, "sqlite")
    assert refused == {} and checks["in_season"]["form"] == "references"
    time = "" if kind == "Date" else " 10:00:00.000000"
    for child in ("TEXT", day):
        for parent in ("TEXT", day):
            with closing(sqlite3.connect(":memory:")) as database:
                database.execute(f"CREATE TABLE trips (id INTEGER, day {child})")
                database.execute(f"CREATE TABLE seasons (day {parent} UNIQUE)")
                days = [(f"2024-01-0{n}{time}",) for n in range(1, 6)]
                rows = [(n, value) for n, (value,) in enumerate(days)]
                database.executemany("INSERT INTO trips VALUES (?, ?)", rows)
                database.executemany("INSERT INTO seasons VALUES (?)", days[:3])
                assert database.execute(checks["in_season"]["sql"]).fetchall() == [(2,)]
                rows_sql = checks["in_season"]["rows_sql"]
                assert database.execute(rows_sql).fetchall() == rows[3:]
                plan = database.execute(f"EXPLAIN QUERY PLAN {rows_sql}").fetchall()
                assert any("SEARCH q " in step[3] for step in plan), plan


def _instant_reference(root: Path, target: str, *storages: dict[str, Any]) -> Any:
    """The check that each `at` of `lines` is a `p` of `prices`, over their two storages."""
    named = {"mysql": "mysql.table", "sqlite": "sqlite.table"}[target]
    module = (
        "shape Line:\n    id: Int\n    at: Instant | None\n    line_key = unique(id)\n\n"
        "shape Price:\n    p: Instant\n    price_key = unique(p)\n\n"
        f'source lines: Line = {named}("lines")\nsource prices: Price = {named}("prices")\n\n'
        "relationship Priced(line: Line, price: Price):\n    line.at == price.p\n\n"
        "check priced:\n    from lines\n"
        "    ensure at is None or any(Priced(lines, x) for x in prices)\n"
    )
    entries = [
        checked.source(target, "main.pietto", name, fields)
        for name, fields in (
            ("lines", {"id": "Int", "at": "Timestamp?"}),
            ("prices", {"p": "Timestamp"}),
        )
    ]
    for entry, storage in zip(entries, storages, strict=True):
        entry["fields"][-1]["representation"].update(
            storage=storage, domain={"kind": "instant"}
        )
    document = checked.contract(target, *entries)
    if target == "mysql":
        document["environment"].append(instants.ZONE)
    root = checked.write(root, {"main.pietto": module}, document)
    checks, refused = _project_checks(root, target)
    assert refused == {}
    assert checks["priced"]["form"] == "references"
    return checks["priced"]


@pytest.mark.parametrize("child", [0, 1])
@pytest.mark.parametrize("parent", [0, 1])
def test_a_references_check_compares_the_instants_of_two_sqlite_storages(
    tmp_path: Path, child: int, parent: int
) -> None:
    """One table keeps the text of a time and the other its microseconds since 1970. The
    parent's index finds it."""
    storages = instants.STORAGES["sqlite"]
    check = _instant_reference(tmp_path, "sqlite", storages[child], storages[parent])

    def kept(storage: int, text: str) -> object:
        time = datetime.fromisoformat(text)
        micros = (time - datetime(1970, 1, 1)) // timedelta(microseconds=1)
        return micros if storage else text

    times = (
        f"{_FIRST}.000000",
        _LAST,
        "1969-12-31 23:59:59.999999",
        "1970-01-01 00:00:00.000000",
        "2024-03-10 07:00:00.000001",
    )
    # Each one a microsecond beside a time that is there.
    absent = ("1969-12-31 23:59:59.999998", "2024-03-10 07:00:00.000002")
    for types in (("TEXT", "INTEGER"), ("DATETIME", "DATETIME")):
        with closing(sqlite3.connect(":memory:")) as database:
            database.execute(f"CREATE TABLE lines (id INTEGER, at {types[child]})")
            database.execute(f"CREATE TABLE prices (p {types[parent]} UNIQUE)")
            rows = [kept(child, time) for time in (*times, *absent)]
            database.executemany(
                "INSERT INTO lines VALUES (?, ?)", enumerate((*rows, None))
            )
            database.executemany(
                "INSERT INTO prices VALUES (?)", [(kept(parent, t),) for t in times]
            )
            assert database.execute(check["sql"]).fetchall() == [(2,)]
            rows_sql = check["rows_sql"]
            assert {row[0] for row in database.execute(rows_sql)} == {5, 6}
            plan = database.execute(f"EXPLAIN QUERY PLAN {rows_sql}").fetchall()
            assert any("SEARCH q " in step[3] for step in plan), plan


@pytest.mark.parametrize(
    ("child", "parent", "cast"),
    [
        (("my_timestamp", 6), ("my_timestamp", 6), False),
        (("my_datetime", 3), ("my_datetime", 3), False),
        (("my_datetime", 6), ("my_timestamp", 6), True),
        (("my_timestamp", 0), ("my_timestamp", 3), True),
        (("my_datetime", 0), ("my_datetime", 6), True),
    ],
)
def test_a_mysql_references_check_casts_the_times_of_two_storages(
    tmp_path: Path, child: tuple[str, int], parent: tuple[str, int], cast: bool
) -> None:
    """MySQL rounds the other side to the places of an indexed column and tests it no more, so
    12:00:00.4 was found among whole seconds."""
    storages = [
        {"kind": kind, "fractional_seconds": places} for kind, places in (child, parent)
    ]
    check = _instant_reference(tmp_path, "mysql", *storages)
    sides = ("`q`.`p`", "`s`.`at`")
    if cast:
        sides = (f"CAST({sides[0]} AS DATETIME(6))", f"CAST({sides[1]} AS DATETIME(6))")
    for statement in (check["sql"], check["rows_sql"]):
        assert f"WHERE {sides[0]} = {sides[1]})" in statement


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_a_repeated_float_key_is_shown_with_one_zero(
    tmp_path: Path, target: str
) -> None:
    """The two zeros are one key; the row that the database takes first does not choose the
    sign."""
    # A SQLite column of REAL affinity keeps no sign of a zero.
    connector, column = {
        "duckdb": ("duckdb.arrow", "DOUBLE"),
        "sqlite": ("sqlite.table", ""),
    }[target]
    module = (
        "shape Item:\n    id: Int\n    price: Float | None\n    k = unique(price)\n\n"
        f'source items: Item = {connector}("items")\n'
    )
    entry = checked.source(
        target, "main.pietto", "items", {"id": "Int", "price": "Float?"}
    )
    document = checked.contract(target, entry)
    root = checked.write(tmp_path, {"main.pietto": module}, document)
    check = _project_checks(root, target)[0]["items.k"]
    query: Query
    if target == "sqlite":
        database: Any = sqlite3.connect(":memory:")
        query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: E731
    else:
        database = pytest.importorskip("duckdb").connect()
        query = _duckdb_query(database)
    for zeros in ("-0.0", "0.0"), ("0.0", "-0.0"):
        database.execute("DROP TABLE IF EXISTS items")
        database.execute(f"CREATE TABLE items (id BIGINT, price {column})")
        for zero in zeros:
            database.execute(f"INSERT INTO items VALUES (1, CAST('{zero}' AS DOUBLE))")
        assert query(check, "sql") == [(1,)]
        assert str(query(check, "rows_sql")) == "[(0.0, 2)]"


SMALL = """type Small = Int ensure self < 9

shape Item:
    id: Int
    code: Text | None
    size: Small | None
    code_key = unique(code)

source items: Item = {connector}

table copies:
    from items
    select id

check positive:
    from items
    ensure id > 0
"""
ITEM = {"id": "Int", "code": "Text?", "size": "Int?"}


def _small(target: str) -> str:
    return SMALL.replace("{connector}", checked.CONNECTORS[target].format("items"))


def _project_emit(
    capsys: pytest.CaptureFixture[str], root: Path, target: str, *options: str
) -> tuple[int, str, str]:
    code = cli.main(
        ["emit-sql", "--project", str(root), "--dialect", target]
        + ["--emission-contract", "contract.json", *options]
    )
    out, err = capsys.readouterr()
    return code, out, err


def test_a_projects_rule_is_one_document_with_its_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A fixed statement on one line, a condition that a second query tests and a lone `any(...)`,
    with the table and the columns of the contract; Python returns the bytes that the CLI prints."""
    root = checked.project(tmp_path, "postgres")
    name = "children.amount.domain"
    select = ["--module", "main.pietto", "--kind", "check", "--name"]
    code, out, err = _project_emit(capsys, root, "postgres", *select, name)
    assert (code, err) == (0, "")
    source = {
        "module": "main.pietto",
        "name": "children",
        "relation": {"namespace": "app", "name": "children"},
    }
    columns = ["id", "parent_code", "region", "parent_weight", "amount", "age"]
    outputs = [(column, column) for column in [*columns, "status"]]
    fields = ", ".join(
        f'"s"."{column}" AS "{field}"'
        for column, field in [*outputs, ("c_kind", "kind"), ("born", "born")]
    )
    tail = (
        'FROM "app"."children" AS "s" '
        'WHERE "s"."amount" IS NOT NULL AND ("s"."amount" > 10)'
    )
    assert json.loads(out) == {
        "format": "pietto.check-emission.v1",
        "mode": "project",
        "status": "VERIFIED",
        "dialect": "postgres",
        "owner": {"module": "main.pietto", "kind": "check", "name": name},
        "checks": [
            {
                "name": name,
                "kind": "domain",
                "form": None,
                "source": "children",
                "relation": source["relation"],
                "fields": ["amount"],
                "roles": [],
                "sql": f'SELECT COUNT(*) AS "violations" {tail}',
                "sources": [source],
                "rows_sql": f"SELECT {fields} {tail}",
                "rows_sources": [source],
            }
        ],
        "diagnostics": [],
    }
    for rule in (name, "children.age.type.Age", "covered", "heavy_parent"):
        _, out, _ = _project_emit(capsys, root, "postgres", *select, rule)
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="check",
            name=rule,
            dialect="postgres",
            emission_contract="contract.json",
        )
        assert (emitted.status, emitted.document) == ("VERIFIED", out.encode())
        (check,) = json.loads(out)["checks"]
        # A database plans `NOT EXISTS` as an anti join, and not under a COALESCE.
        alone = "NOT EXISTS (" in check["sql"]
        assert alone == (rule in ("covered", "heavy_parent"))
        assert ("NOT COALESCE(" in check["sql"]) == rule.endswith(".type.Age")
    parents = {
        "module": "a_parents.pietto",
        "name": "people",
        "relation": {"namespace": "app", "name": "parents"},
    }
    _, out, _ = _project_emit(capsys, root, "postgres", *select, "covered")
    assert json.loads(out)["checks"][0]["sources"] == [source, parents]


def test_the_rules_of_a_project_are_selected_by_module_kind_and_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`--all` adds the declared checks of the root package to its tables; `--kind check` selects
    every rule of it, or those of a dependency's module that `--module` names."""
    library = _TreePackage(
        "vendor/base", "base", (("main.pietto", _small("mysql").encode()),)
    )
    app = _TreePackage(
        "app", "app", (("main.pietto", _small("mysql").encode()),), ("vendor/base",)
    )
    _write_package_tree(tmp_path, library, app)
    modules = ("app/main.pietto", "vendor/base/main.pietto")
    sizes = {"size": {"min": "0", "max": "9"}}
    document = checked.contract(
        "mysql",
        *(checked.source("mysql", at, "items", ITEM, sizes) for at in modules),
    )
    (tmp_path / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    implied = [
        "items.id.not_null",
        "items.code.domain",
        "items.size.type.Small",
        "items.size.domain",
        "items.code_key",
    ]
    for options, found in (
        ([], [("app", "table", "copies"), ("app", "check", "positive")]),
        (["--kind", "table"], [("app", "table", "copies")]),
        (["--kind", "check"], [("app", "check", rule) for rule in implied]),
        (
            ["--kind", "check", "--module", modules[1]],
            [("vendor/base", "check", rule) for rule in implied],
        ),
        (["--name", "positive"], [("app", "check", "positive")]),
        (
            ["--name", "items.code_key", "--kind", "check"],
            [("app", "check", implied[-1])],
        ),
    ):
        code, out, err = _project_emit(
            capsys, tmp_path, "mysql", "--all", "--format", "json", *options
        )
        batch = json.loads(out)
        assert (code, err, batch["status"]) == (0, "", "VERIFIED"), batch
        if options[:2] == ["--kind", "check"] and "--name" not in options:
            found = [*found, (found[0][0], "check", "positive")]
        assert [
            (
                item["owner"]["module"].removesuffix("/main.pietto"),
                item["owner"]["kind"],
                item["owner"]["name"],
            )
            for item in batch["items"]
        ] == found
        for item in batch["items"]:
            select = [
                f"--{key}={item['owner'][key]}" for key in ("module", "kind", "name")
            ]
            _, single, _ = _project_emit(capsys, tmp_path, "mysql", *select)
            assert json.loads(single) == item["document"]
    for options, message in (
        (
            ["--module", modules[0], "--kind", "check", "--name", "items.none"],
            "app/main.pietto declares no check, table or query named by --name; its checks, tables and "
            "queries: copies, items.code.domain, items.code_key, items.id.not_null, "
            "items.size.domain, items.size.type.Small, positive.",
        ),
        (
            ["--module", modules[1], "--kind", "table", "--name", "copies"],
            None,
        ),
        # A dependency's tables have no SQL of their own, so none to rely on a rule.
        (["--module", modules[1], "--kind", "check", "--name", "copies"], None),
        (["--all", "--name", "items.code_key"], None),
    ):
        code, out, _ = _project_emit(capsys, tmp_path, "mysql", *options)
        failed = json.loads(out)
        (error,) = (failed.get("failure") or failed)["cli_errors"]
        assert (code, error["kind"]) == (2, "emission_selector")
        assert message is None or error["message"] == message


@pytest.mark.skipif(
    sys.platform not in ("linux", "win32"), reason="needs the batch writer"
)
def test_a_dbt_package_tests_a_dependencys_source_by_its_rules_and_not_its_checks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    shared = _small("postgres") + "\nexport (source items)\n"
    library = _TreePackage("vendor/base", "base", (("main.pietto", shared.encode()),))
    main = """from "package:example/base/main.pietto" import source items

query ids:
    from items
    select id

check local:
    from items
    ensure id < 100
"""
    app = _TreePackage(
        "app", "app", (("main.pietto", main.encode()),), ("vendor/base",)
    )
    _write_package_tree(tmp_path, library, app)
    document = checked.contract(
        "postgres",
        checked.source(
            "postgres",
            "vendor/base/main.pietto",
            "items",
            ITEM,
            {"size": {"min": "0", "max": "9"}},
        ),
    )
    (tmp_path / "contract.json").write_text(json.dumps(document), encoding="utf-8")
    package = tmp_path / "dbt"
    arguments = ["export-dbt", "--project", str(tmp_path), "--prefix", "shop"]
    arguments += ["--emission-contract", "contract.json", "--data-tests"]
    code = cli.main([*arguments, "--output", str(package)])
    assert (code, capsys.readouterr().err) == (0, "")
    assert sorted(path.name for path in (package / "tests").iterdir()) == [
        f"shop__{rule}.sql"
        for rule in (
            "items.code.domain",
            "items.code_key",
            "items.id.not_null",
            "items.size.domain",
            "items.size.type.Small",
            "local",
        )
    ]


@pytest.mark.parametrize("target", checked.TARGETS)
def test_a_querys_name_selects_the_rules_that_its_sql_relies_on(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], target: str
) -> None:
    """One document of the statements that the rules have alone, with the roles that they have for
    the query, and then of the collations that it relies on; a query that the target refuses is
    refused as it is without `--kind check`."""
    root = checked.relied(tmp_path, target)
    relies = checked.relies(target)
    names = re.findall(
        "^(query|table) (.*):$", (root / "main.pietto").read_text("utf-8"), re.M
    )
    emitted = compile_all_sql(
        root, kind="check", dialect=target, emission_contract="contract.json"
    )
    alone = {
        item["owner"]["name"]: item["document"]["checks"][0]
        for item in json.loads(emitted.document)["items"]
    }
    assert {rule for rules in relies.values() for rule in rules} <= set(alone)
    for kind, name in names:
        select = ["--module", "main.pietto", "--name", name, "--kind"]
        code, out, err = _project_emit(capsys, root, target, *select, "check")
        document = json.loads(out)
        every = ["--all", "--kind", "check", "--name", name, "--format", "json"]
        batch = json.loads(_project_emit(capsys, root, target, *every)[1])
        assert [(item["owner"], item["document"]) for item in batch["items"]] == [
            ({"module": "main.pietto", "kind": kind, "name": name}, document)
        ]
        own = _project_emit(capsys, root, target, *select, kind)
        if name not in relies:
            assert (code, out, err) == own
            assert (code, document["status"]) == (1, "BLOCKED")
            continue
        assert (code, err, own[0]) == (0, "", 0), out
        collated = document["checks"][len(relies[name]) :]
        assert document == {
            "format": "pietto.check-emission.v1",
            "mode": "project",
            "status": "VERIFIED",
            "dialect": target,
            "owner": {"module": "main.pietto", "kind": kind, "name": name},
            "checks": [
                alone[rule] | {"roles": roles} for rule, roles in relies[name].items()
            ]
            + collated,
            "diagnostics": [],
        }
        # The one Text that these queries compare, sort or group.
        roles = {
            "averages": ["group"],
            "through": ["group"],
            "again": ["group"],
            "regions": ["compare", "group"],
            "regions_with_none": ["compare", "group"],
        }
        declared = name in roles and target in ("postgres", "mysql")
        assert [
            (check["kind"], check["name"], check["fields"], check["roles"])
            for check in collated
        ] == [
            ("collation", "customers.region.collation", ["region"], roles.get(name))
        ] * declared
        select += ["check", "--format", "text"]
        code, out, err = _project_emit(capsys, root, target, *select)
        assert (code, err) == (0, "")
        headings = [line for line in out.splitlines() if line.startswith("-- module")]
        assert headings == ["-- module: data.pietto"] * (2 * len(document["checks"]))


@pytest.mark.parametrize("target", ["duckdb", "sqlite"])
def test_the_rules_that_a_query_relies_on_find_one_seeded_violation(
    tmp_path: Path, target: str
) -> None:
    """Each count is 0 while the declared facts hold, and 1 after one NULL or one second row."""
    root = checked.relied(tmp_path, target)
    engine: Any = sqlite3
    types = {"Int": "INTEGER", "Text": "TEXT", "Date": "TEXT", "Decimal": "INTEGER"}
    if target == "duckdb":
        engine = pytest.importorskip("duckdb")
        types = {"Int": "BIGINT", "Text": "VARCHAR", "Date": "DATE"}
        types["Decimal"] = "DECIMAL(6, 2)"
    seeded = set()
    for name, rules in checked.relies(target).items():
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="check",
            name=name,
            dialect=target,
            emission_contract="contract.json",
        )
        checks = json.loads(emitted.document)["checks"]
        assert [check["name"] for check in checks] == [*rules]
        for broken in (None, *rules):
            database = engine.connect(":memory:")
            for statement in checked.relied_tables(types):
                database.execute(statement)
            if broken is not None:
                database.execute(checked.breaking(broken))
                seeded.add(broken)
            query: Query = _duckdb_query(database)
            if target == "sqlite":
                query = lambda check, member: database.execute(check[member]).fetchall()  # noqa: B023, E731
            counts = {check["name"]: query(check, "sql") for check in checks}
            for rule, count in counts.items():
                expected = int(rule == broken)
                assert count == [(expected,)], (name, broken, rule)
                (check,) = [check for check in checks if check["name"] == rule]
                assert len(query(check, "rows_sql")) == expected
    assert len(seeded) == (11 if target == "duckdb" else 12)


def test_a_file_selects_the_rules_that_a_query_relies_on(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """As in a project, but for the file's own document; a query that the target refuses is
    refused, and does not stop another."""
    text = checked.relied_file('{{target}}.table("{}")')
    path = _file(tmp_path, "postgres", text)
    code, out, _ = _emit(capsys, path, "postgres", "--format", "json")
    alone = {check["name"]: check for check in json.loads(out)["checks"]}
    assert code == 0
    # A file's proofs are those of each relation that the query reads, all its outputs included.
    for name, rules in checked.relies_in_file().items():
        code, out, err = _emit(
            capsys, path, "postgres", "--name", name, "--format", "json"
        )
        document = json.loads(out)
        kind = "table" if name in ("averages", "facts", "kept_bills") else "query"
        assert (code, err) == (0, "")
        assert document["owner"] == {"module": str(path), "kind": kind, "name": name}
        assert document["checks"] == [
            alone[rule] | {"roles": roles} for rule, roles in rules.items()
        ]
        code, out, err = _emit(capsys, path, "postgres", "--name", name)
        assert (code, err) == (0, "")
        assert [line for line in out.splitlines() if line.startswith("--")] == [
            f"-- {alone[rule]['kind']} {rule}{rows}"
            for rule in rules
            for rows in ("", " rows")
        ]

    path = _file(tmp_path, "mysql", text)
    code, out, err = _emit(capsys, path, "mysql", "--name", "plain")
    assert (code, err) == (0, "")
    assert "orders.id.not_null" in out
    code, out, err = _emit(capsys, path, "mysql", "--name", "first_amount")
    assert (code, out) == (1, "")
    assert err.endswith(
        "MySQL SQL emission is not implemented for RelationIR: first_amount. MySQL has no "
        "ordered first or last yet; emit with --dialect postgres\n"
    )


def test_min_and_max_windows_rely_on_no_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Rows that tie share a `min` or `max` over the default frame, whatever MySQL's SQL does to read
    many of them at once: a table without the key, or a view, gives the same rows."""
    calls = ["max(items.size)", "min(items.size)", "max(items.id)"]
    windows = {
        "one": ["order by items.id"] * 3,
        "three": [
            "order by items.id",
            "order by items.id desc",
            "order by items.size, items.id",
        ],
    }
    text = (
        "shape Item:\n    id: Int\n    size: Int | None\n    item_key = unique(id)\n\n"
        'source items: Item = mysql.table("app.items")\n'
        'source others: Item = mysql.table("app.others")\n'
    )
    joined = "    inner join others on others.id == items.size\n"
    queries = {
        f"{name}{suffix}": (join, orders)
        for name, orders in windows.items()
        for suffix, join in (("", ""), ("_joined", joined))
    }
    for name, (join, orders) in queries.items():
        text += f"\nquery {name}:\n    from items\n{join}    select:\n" + "".join(
            f"        v{n} = {call} window({order})\n"
            for n, (call, order) in enumerate(zip(calls, orders, strict=True))
        )
    fields = {"id": "Int", "size": "Int?"}
    sources = [
        checked.source("mysql", "main.pietto", table, fields)
        for table in ("items", "others")
    ]
    root = checked.write(
        tmp_path / "project",
        {"main.pietto": text},
        checked.contract("mysql", *sources),
    )
    path = _file(tmp_path, "mysql", text)
    for name in queries:
        shown = _emit(capsys, path, "mysql", "--name", name, "--format", "json")
        select = ["--module", "main.pietto", "--name", name, "--kind", "check"]
        for code, out, err in (shown, _project_emit(capsys, root, "mysql", *select)):
            assert (code, err) == (0, ""), out
            assert "unique" not in {
                check["kind"] for check in json.loads(out)["checks"]
            }


def test_a_rule_that_a_project_cannot_state_leaves_the_others(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A key without an equality is BLOCKED at its declaration, and a type's `ensure` that reads more
    than its value blocks the rules of that type alone, among the rules of one analysis."""
    text = _small("postgres").replace("code: Text | None", "code: Json | None")
    text = text.replace(
        "source items",
        "    sized = check(size is None or size > id)\n\nsource items",
        1,
    )
    root = checked.write(
        tmp_path,
        {"main.pietto": text},
        checked.contract(
            "postgres",
            checked.source(
                "postgres", "main.pietto", "items", ITEM | {"code": "Json?"}
            ),
        ),
    )
    options = ["--all", "--kind", "check", "--output", str(tmp_path / "out")]
    code, out, err = _project_emit(capsys, root, "postgres", *options)
    batch = json.loads(out)
    assert (code, err, batch["status"]) == (1, "", "BLOCKED")
    assert not (tmp_path / "out").exists()
    assert {
        item["owner"]["name"]: [
            (blocker["code"], blocker["subject"]["detail"], blocker["location"]["line"])
            for blocker in item["document"].get("blockers", [])
        ]
        for item in batch["items"]
    } == {
        "items.id.not_null": [],
        "items.size.type.Small": [],
        "items.code_key": [("PIE-B1003", "check_condition_not_admitted", 7)],
        "items.sized": [],
        "positive": [],
    }
    code, out, err = _project_emit(
        capsys,
        root,
        "postgres",
        *["--module", "main.pietto", "--kind", "check", "--name", "items.code_key"],
        *["--format", "text"],
    )
    assert (code, out) == (1, "")
    assert (
        "PIE-B1003" in err and "check_condition_not_admitted (main.pietto:7:5)" in err
    )

    wrong = "type Small = Int ensure self < LIMIT and other > 1"
    (root / "main.pietto").write_text(
        text.replace("type Small = Int ensure self < 9", wrong).replace("LIMIT", "9"),
        encoding="utf-8",
    )
    code, out, _ = _project_emit(capsys, root, "postgres", "--all", "--kind", "check")
    blocked = {
        item["owner"]["name"]: [
            found["code"] for found in item["document"].get("diagnostics", [])
        ]
        for item in json.loads(out)["items"]
        if item["document"]["status"] != "VERIFIED"
    }
    assert (code, blocked) == (
        1,
        {"items.code_key": [], "items.size.type.Small": ["PIE-S2102"]},
    )


AGES = {
    "main.pietto": """from "b.pietto" import type Age as Grown

type Age = Grown:
    ensure self < 200

shape Item:
    id: Int
    age: Age | None

source items: Item = {connector}
""",
    # `Between` has an `ensure` too, and `b.pietto` declares an `Age` of its own.
    "b.pietto": """from "c.pietto" import type Age as Between

export type Age

type Age = Between:
    ensure self >= 18
""",
    "c.pietto": """export type Age

type Age = Int:
    ensure self != 99
""",
}


@pytest.mark.parametrize("target", checked.TARGETS)
def test_aliases_of_one_name_from_three_modules_are_three_rules(
    tmp_path: Path, target: str
) -> None:
    connector = checked.CONNECTORS[target].format("items")
    root = checked.write(
        tmp_path,
        {name: text.replace("{connector}", connector) for name, text in AGES.items()},
        checked.contract(
            target,
            checked.source(
                target, "main.pietto", "items", {"id": "Int", "age": "Int?"}
            ),
        ),
    )
    checks, refused = _project_checks(root, target)
    assert refused == {}
    limits = {"": "200", ".2": "18", ".3": "99"}
    # Any column of a SQLite table can hold a value of another type.
    ids, ages = (
        (["items.id.domain"], ["items.age.domain"]) if target == "sqlite" else ([], [])
    )
    ages = [f"items.age.type.Age{number}" for number in limits] + ages
    assert [*checks] == ["items.id.not_null", *ids, *ages]
    for number, limit in limits.items():
        emitted = compile_sql(
            root,
            module="main.pietto",
            kind="check",
            name=f"items.age.type.Age{number}",
            dialect=target,
            emission_contract="contract.json",
        )
        (check,) = json.loads(emitted.document)["checks"]
        assert check == checks[check["name"]]
        found = [value for value in limits.values() if value in check["sql"]]
        assert found == [limit]


@pytest.mark.parametrize("target", checked.TARGETS)
def test_a_fixed_rule_needs_no_promise_about_the_rows(
    tmp_path: Path, target: str
) -> None:
    """What a contract promises of its rows with `row_domain_matches` is what the fixed rules test,
    so they are the same without it, or with the value false; a rule that relies on it is refused,
    and so is each rule of a source that may be no plain relation. A rule that reads no source has
    its SQL in any case."""
    whole, refused = _project_checks(checked.project(tmp_path, target), target)
    path = tmp_path / "contract.json"
    contract = json.loads(path.read_text(encoding="utf-8"))
    fixed = {
        name: check
        for name, check in whole.items()
        if check["kind"] in ("not_null", "unique", "domain")
        or check["form"] == "references"
    }
    unread = {name: check for name, check in whole.items() if not check["sources"]}
    fixed |= unread
    relying = {*whole, *refused} - set(fixed)
    for value, dropped, left, detail in (
        ([], "row_domain_matches", fixed, "row_domain_premise_missing"),
        ([False], "row_domain_matches", fixed, "row_domain_premise_missing"),
        ([], "read_only_object", unread, "read_only_premise_missing"),
    ):
        for source in contract["sources"]:
            source["premises"] = [
                {"key": key, "scope": "source", "value": held}
                for key in ("row_domain_matches", "read_only_object")
                for held in (value if key == dropped else [True])
            ]
        path.write_text(json.dumps(contract), encoding="utf-8")
        checks, refused = _project_checks(tmp_path, target)
        assert checks == left
        assert set(refused) >= relying
        assert detail in set(refused.values())


def test_each_refused_rule_of_a_batch_is_named_in_text(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The rules that two sources of one shape imply are refused at one place, the shape."""
    module = "shape Item:\n    id: Int\n    note: Json\n\n" + "\n".join(
        f'source {name}: Item = duckdb.arrow("{name}")\n' for name in ("old", "new")
    )
    fields = {"id": "Int", "note": "Json"}
    sources = (
        checked.source("duckdb", "main.pietto", name, fields) for name in ("old", "new")
    )
    root = checked.write(
        tmp_path, {"main.pietto": module}, checked.contract("duckdb", *sources)
    )
    options = ("--all", "--kind", "check", "--format", "text")
    code, out, err = _project_emit(capsys, root, "duckdb", *options)
    assert (code, out.count("-- not_null ")) == (1, 8)
    old, new = (
        f"-- domain {name}.note.domain\n-- module: main.pietto\n"
        for name in ("old", "new")
    )
    before, _, first = err.partition(old)
    first, _, second = first.partition(new)
    assert (before, first) == ("", second)
    assert "check_condition_not_admitted (main.pietto:3:5)" in first


def test_each_selected_query_with_a_refused_rule_is_named_in_text(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The statement of a rule computes and needs a premise that the query itself does not."""
    names = ("main.pietto", "other.pietto")
    sources = [
        checked.source("postgres", name, "items", {"id": "Int"}) for name in names
    ]
    module = """shape Item:
    id: Int

source items: Item = postgres.table("items")

query picks:
    from items
    select id
"""
    document = checked.contract("postgres", *sources)
    document["environment"] = [
        item
        for item in document["environment"]
        if item["key"] != "operator_environment"
    ]
    root = checked.write(tmp_path, dict.fromkeys(names, module), document)
    options = ("--all", "--name", "picks", "--format", "text", "--kind")
    assert _project_emit(capsys, root, "postgres", *options, "query")[0] == 0
    code, out, err = _project_emit(capsys, root, "postgres", *options, "check")
    assert (code, out) == (1, "")
    refused = err.split("-- query picks\n")
    assert refused[0] == ""
    for name, text in zip(names, refused[1:], strict=True):
        assert text.startswith(f"-- module: {name}\n")
        assert f"operator_environment_premise_missing ({name}:2:5)" in text


def test_a_projects_rule_as_text_names_its_module_and_its_sources(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    root = checked.project(tmp_path, "duckdb")
    select = ["--module", "main.pietto", "--kind", "check", "--name", "covered"]
    path = tmp_path / "covered.json"
    code, out, err = _project_emit(
        capsys, root, "duckdb", *select, "--format", "text", "--output", str(path)
    )
    assert (code, err) == (0, "")
    (check,) = json.loads(path.read_text(encoding="utf-8"))["checks"]
    assert "pietto_arrow_1" in check["sql"]
    sources = """-- module: main.pietto
-- source: main.pietto children (arrow.children)
-- source: a_parents.pietto people (arrow.parents)
"""
    assert out == (
        f"-- check covered\n{sources}{check['sql']};\n\n"
        f"-- check covered rows\n{sources}{check['rows_sql']};\n\n"
    )


@pytest.mark.parametrize("digits", [((65, 30), (36, 0)), ((65, 0), (65, 30))])
def test_a_coverage_of_two_decimals_that_no_mysql_type_holds_names_its_cause(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    digits: tuple[tuple[int, int], tuple[int, int]],
) -> None:
    select = ["--module", "main.pietto", "--kind", "check", "--name", "rated"]
    for target in ("mysql", "postgres"):
        root = checked.keys(tmp_path / target, target, digits)
        code, out, err = _project_emit(
            capsys, root, target, *select, "--format", "text"
        )
        if target == "postgres":
            assert (code, err) == (0, "")
            continue
        assert (code, out) == (1, "")
        assert "check_condition_not_admitted" in err
        assert "no MySQL type holds both" in err


@pytest.mark.parametrize(("target", "quote"), [("postgres", '"'), ("mysql", "`")])
def test_a_servers_count_reads_what_its_rule_names_and_a_column_to_count_by(
    tmp_path: Path, target: str, quote: str
) -> None:
    """The columns that the count of each rule needs in the database, as docs/execution.md says."""
    connector = checked.CONNECTORS[target].format("items")
    text = f"""type Small = Int ensure self < 9

shape Item:
    id: Int
    size: Small | None
    price: Int
    item_id = unique(id)
    sound = check(id > 0)

source items: Item = {connector}

table others:
    from items
    select id

check whole:
    from items
    ensure id > 0

check chosen:
    from items
    select id
    ensure id > 0

check grouped:
    from items
    group by id
    ensure count() < 2

check filtered:
    from items
    where id > 1
    select id
    ensure id > 0

check filtered_groups:
    from items
    where id > 1
    group by id
    ensure count() < 2

check named:
    from items
    let twice = id + id
    select id
    ensure twice > 0

check asked:
    from items
    select id
    ensure any(o.id == items.id for o in items)

check joined:
    from items
    inner join others on items.id == others.id
    select id = items.id
    ensure items.id > 0
"""
    fields = {"id": "Int", "size": "Int?", "price": "Int"}
    root = checked.write(
        tmp_path,
        {"main.pietto": text},
        checked.contract(
            target, checked.source(target, "main.pietto", "items", fields)
        ),
    )
    found, refused = _project_checks(root, target)
    assert not refused
    read = {
        name: {field for field in fields if f"{quote}{field}{quote}" in check["sql"]}
        for name, check in found.items()
    }
    one = {"id"}
    assert read == {
        "items.id.not_null": one,
        "items.price.not_null": {"price"},
        "items.size.type.Small": {"id", "size"},
        "items.item_id": one,
        "items.sound": one,
        "whole": one,
        "chosen": one,
        "grouped": one,
        "filtered": one,
        "filtered_groups": one,
        "named": one,
        "asked": one,
        "joined": one,
    }


REPLAY = Path(__file__).parent / "fixtures/checks/check_replay_v1.json"


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_saved_server_rows_are_those_of_the_oracle(
    tmp_path: Path, target: str
) -> None:
    """The count and the rows that the pinned server returned for each fixed statement of the two
    fixture projects: the statement is still the one that ran, and the rows are the oracle's."""
    saved = json.loads(REPLAY.read_text(encoding="utf-8"))[target]
    model, refused = _project_checks(
        checked.project(tmp_path / "model", target), target
    )
    assert refused == {}
    domains, _ = _project_checks(checked.domains(tmp_path / "domains", target), target)
    fixed = [
        name
        for name, check in model.items()
        if check["kind"] in ("not_null", "unique", "domain")
        or check["form"] == "references"
    ]
    assert [entry["name"] for entry in saved["model"]] == fixed
    data = oracle.tables(saved["seed"])
    assert saved["tables"] == data
    expected = checked.violations(target, data)
    tables = checked.domain_tables(target)
    entries = {entry["name"]: entry for entry in saved["model"] + saved["domains"]}
    ran = {name: model[name] for name in fixed} | {
        name: check for name, check in domains.items() if check["kind"] == "domain"
    }
    assert set(entries) == set(ran)
    for name, check in ran.items():
        for member in ("sql", "rows_sql"):
            digest = hashlib.sha256(check[member].encode()).hexdigest()
            assert entries[name][f"{member}_sha256"] == digest, f"{name}: {member}"
    assert (
        oracle.differences(
            [model[name] for name in fixed],
            {name: expected[name] for name in fixed},
            lambda check, member: [
                tuple(row)
                for row in (
                    [[entries[check["name"]]["count"]]]
                    if member == "sql"
                    else entries[check["name"]]["rows"]
                )
            ],
        )
        == []
    )
    for table, (_, outside) in tables.items():
        entry = entries[f"{table}.value.domain"]
        assert entry["count"] == len(outside), table
        assert {row[0] for row in entry["rows"]} == outside, table
    # A key of a hash join that does not hold a value of the other side is no match.
    keys, _ = _project_checks(checked.keys(tmp_path / "keys", target), target)
    rated = keys["rated"]
    for member in ("sql", "rows_sql"):
        digest = hashlib.sha256(rated[member].encode()).hexdigest()
        assert saved["keys"][f"{member}_sha256"] == digest, f"rated: {member}"
    assert saved["keys"]["count"] == len(checked.UNRATED)
    assert {row[0] for row in saved["keys"]["rows"]} == checked.UNRATED
