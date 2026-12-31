"""The calendar calls on Date and Timestamp in SQL emission, per target and mode.

`check` admits the calendar parts, `months_between`, `add_months` of a
Timestamp and the `quarter`, `week` and `second` truncation units, and every
target emits them. What PostgreSQL and MySQL returned for them is in
`tests/test_sql_time_engine_replay.py`; DuckDB and SQLite run them in the tests
of their routes and in `tests/test_sql_sqlite_native.py`.
"""

from __future__ import annotations

from contextlib import closing
from pathlib import Path
import re
import sqlite3
from typing import Any

import pytest

import _pietto_sql_time as time_forms
from _pietto_cli_public import emit_sql


@pytest.mark.parametrize("field", ("d", "ts"))
@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb"))
def test_tables_that_each_shift_the_date_before_multiply_nothing(
    tmp_path: Path, target: str, field: str
) -> None:
    # PostgreSQL and MySQL merge the tables, so a guard that read its date more
    # than once grew by that number at each: past 100,000 expression nodes at 7
    # tables on PostgreSQL and 10 on MySQL, and past any timeout before that. That of a
    # Timestamp reads it three times on MySQL, so some of the tables are kept apart.
    step = f"    select id, {field} = add_months({field}, 1)\n"
    tables = "table s1:\n    from rows\n" + step
    for last in range(1, 40):
        tables += f"table s{last + 1}:\n    from s{last}\n" + step
    body = f"    from s40\n    select id, {field}\n"
    if target != "duckdb":
        text = time_forms.file_text(target, body, f"{tables}query result:")
        emitted = emit_sql(tmp_path, text, target, "--format", "json")
        assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    entry = f"{tables}query result:"
    document = time_forms.project(tmp_path / "p", target, body, entry=entry)
    assert document["status"] == "VERIFIED"


@pytest.mark.parametrize(("dialect", "quote"), (("postgres", '"'), ("mysql", "`")))
def test_lets_that_each_shift_the_date_before_read_it_once(
    tmp_path: Path, dialect: str, quote: str
) -> None:
    query = "    from rows\n    let a0 = d\n"
    for last in range(24):
        query += f"    let a{last + 1} = coalesce(add_months(a{last}, 1), d)\n"
    query += "    select moved = a24\n"
    text = time_forms.file_text(dialect, query)
    emitted = emit_sql(tmp_path, text, dialect, "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    assert emitted.json["artifacts"][0]["sql"].count(f"{quote}d{quote}") == 25


# A call stands in a clause as in a SELECT item, also where the target writes a stage for it.
@pytest.mark.parametrize("target", ("duckdb", "sqlite"))
@pytest.mark.parametrize(
    "body",
    (
        "    where quarter(d) == 1\n    select:\n        id\n",
        "    let r = rows\n    left join r on quarter(r.d) == quarter(rows.d)\n"
        "    select id = rows.id\n",
        "    select:\n        r = row_number() window(partition by quarter(d) order by id)\n",
        "    select:\n        id\n    qualify row_number() window(partition by quarter(d) order by id) == 1\n",
    ),
    ids=("where", "on", "window", "qualify"),
)
def test_a_project_takes_a_call_at_each_position(
    tmp_path: Path, target: str, body: str
) -> None:
    document = time_forms.project(
        tmp_path / "project", target, "    from rows\n" + body
    )
    assert (document["status"], document["diagnostics"]) == ("VERIFIED", [])


@pytest.mark.parametrize(
    "body",
    [
        "    select:\n        id\n    order by:\n        quarter(d)\n        id\n",
        "    select:\n        id\n        k = quarter(d)\n    order by:\n        k\n        id\n",
    ],
    ids=("hidden", "selected"),
)
def test_a_calendar_call_is_an_order_key(tmp_path: Path, body: str) -> None:
    named = "        k = quarter(d)" in body
    for dialect, key, order in (
        (
            "postgres",
            'date_part(\'quarter\', "s0"."d") AS pg_catalog.int8) AS "c1"',
            'ORDER BY "t0"."c1" ASC, "t0"."c2" ASC',
        ),
        (
            "mysql",
            "CAST(QUARTER(`s0`.`d`) AS SIGNED) AS `c1`",
            "ORDER BY `t0`.`c1` ASC, `t0`.`c2` ASC",
        ),
        (
            "duckdb",
            'quarter("',
            "ORDER BY 2 ASC NULLS LAST" if named else 'ORDER BY quarter("',
        ),
        (
            "sqlite",
            "SUBSTR(`s0`.`d`, 6, 2)",
            "ORDER BY 2 ASC NULLS LAST" if named else "ORDER BY (CAST(SUBSTR(",
        ),
    ):
        document = time_forms.project(
            tmp_path / dialect, dialect, "    from rows\n" + body
        )
        assert document["status"] == "VERIFIED", document["blockers"]
        assert key in document["sql"]
        assert order in document["sql"]


LATE = "Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31; filter the rows first"
LATE_TIME = "Pietto Timestamp out of range: the result is outside 1000-01-01 to 9999-12-31 23:59:59.499999; filter the rows first"


@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("quarter(d)", "CAST(date_part('quarter', \"d\") AS bigint)"),
        ("weekday(ts)", "CAST(date_part('isodow', \"ts\") - 1 AS bigint)"),
        ("day_of_year(d)", "CAST(date_part('doy', \"d\") AS bigint)"),
        ("iso_year(ts)", "CAST(date_part('isoyear', \"ts\") AS bigint)"),
        ("iso_week(d)", "CAST(date_part('week', \"d\") AS bigint)"),
        ("second(ts)", 'CAST(floor(EXTRACT(SECOND FROM "ts")) AS bigint)'),
        (
            "microsecond(ts)",
            'CAST(EXTRACT(MICROSECONDS FROM "ts") % 1000000 AS bigint)',
        ),
        ("quarter(None)", "CAST(NULL AS bigint)"),
        ("months_between(ts, None)", "CAST(NULL AS bigint)"),
        (
            "months_between(d, dn)",
            "CAST(12 * (date_part('year', \"dn\") - date_part('year', \"d\"))"
            " + date_part('month', \"dn\") - date_part('month', \"d\")"
            ' - CASE WHEN "d" + make_interval('
            "years => CAST(date_part('year', \"dn\") - date_part('year', \"d\") AS integer), "
            "months => CAST(date_part('month', \"dn\") - date_part('month', \"d\") AS integer))"
            ' > "dn" THEN 1 ELSE 0 END AS bigint)',
        ),
        (
            "add_months(ts, n)",
            '("ts" + make_interval(months => CASE'
            ' WHEN "n" NOT BETWEEN -107999 AND 107999'
            ' OR "ts" + make_interval(months => CAST(GREATEST("n", 0) AS integer)) NOT BETWEEN'
            " TIMESTAMP '1000-01-01' - make_interval(months => CAST(LEAST(\"n\", 0) AS integer))"
            " AND TIMESTAMP '9999-12-31 23:59:59.499999'"
            f' THEN CAST(\'{LATE_TIME}\' || substr(CAST("ts" AS text) || CAST("n" AS text), 1, 0) AS integer)'
            ' ELSE CAST("n" AS integer) END))',
        ),
        ('date_trunc("quarter", ts)', "date_trunc('quarter', \"ts\")"),
        ('date_trunc("second", ts)', "date_trunc('second', \"ts\")"),
        (
            'date_trunc("quarter", d)',
            "CAST(date_trunc('quarter', CAST(\"d\" AS timestamp)) AS date)",
        ),
        (
            'date_trunc("week", ts)',
            "CASE WHEN \"ts\" < TIMESTAMP '1000-01-06'"
            f" THEN CAST('{LATE_TIME}' || substr(CAST(\"ts\" AS text), 1, 0) AS timestamp)"
            " ELSE date_trunc('week', \"ts\") END",
        ),
        (
            'date_trunc("week", d)',
            "CASE WHEN \"d\" < DATE '1000-01-06'"
            f" THEN CAST('{LATE}' || substr(CAST(\"d\" AS text), 1, 0) AS date)"
            " ELSE CAST(date_trunc('week', CAST(\"d\" AS timestamp)) AS date) END",
        ),
    ],
)
def test_postgres_spells_each_call(tmp_path: Path, form: str, sql: str) -> None:
    emitted = time_forms.file_sql(tmp_path, "postgres", time_forms.body(form))
    # A CASE spans lines in a single file; its tokens are the same.
    one_line = " ".join(emitted.split()).replace("( ", "(").replace(" )", ")")
    assert one_line == f'SELECT "id" AS "id", {sql} AS "v" FROM "rows"'


def _mysql_raise(number: int) -> str:
    return f"CAST(9223372036854775807 AS SIGNED) + CAST({number} AS SIGNED)"


def _mysql_months(first: str, second: str) -> str:
    months = "TIMESTAMPDIFF(MONTH, DATE '0001-01-01', {})"
    return f"{months.format(second)} - {months.format(first)}"


# MySQL counts the units from 0001-01-01, a Monday, so that a truncation reads
# its value once, and is right before the year 100 too.
@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("quarter(d)", "QUARTER(`d`)"),
        ("weekday(ts)", "WEEKDAY(`ts`)"),
        ("day_of_year(d)", "DAYOFYEAR(`d`)"),
        # Bare, `2 * YEARWEEK(d, 3) DIV 100` would divide the product.
        ("iso_year(ts)", "CAST(YEARWEEK(`ts`, 3) DIV 100 AS SIGNED)"),
        ("iso_week(d)", "WEEK(`d`, 3)"),
        ("second(ts)", "SECOND(`ts`)"),
        ("microsecond(ts)", "MICROSECOND(`ts`)"),
        ("quarter(None)", "QUARTER(NULL)"),
        (
            "months_between(d, dn)",
            f"CAST({_mysql_months('`d`', '`dn`')} - (DATE_ADD(`d`, INTERVAL"
            f" {_mysql_months('`d`', '`dn`')} MONTH) > `dn`) AS SIGNED)",
        ),
        (
            "add_months(ts, n)",
            "DATE_ADD(`ts`, INTERVAL CASE WHEN `n` NOT BETWEEN"
            " TIMESTAMPDIFF(MONTH, `ts`, TIMESTAMP '1000-01-01 00:00:00') AND"
            " TIMESTAMPDIFF(MONTH, `ts`, TIMESTAMP '9999-12-31 23:59:59.499999')"
            f" THEN {_mysql_raise(7)} ELSE `n` END MONTH)",
        ),
        (
            'date_trunc("quarter", ts)',
            "DATE_ADD(TIMESTAMP '0001-01-01 00:00:00.000000', INTERVAL"
            " TIMESTAMPDIFF(QUARTER, DATE '0001-01-01', `ts`) QUARTER)",
        ),
        (
            'date_trunc("quarter", d)',
            "DATE_ADD(DATE '0001-01-01', INTERVAL"
            " TIMESTAMPDIFF(QUARTER, DATE '0001-01-01', `d`) QUARTER)",
        ),
        (
            'date_trunc("second", ts)',
            "DATE_ADD(TIMESTAMP '0001-01-01 00:00:00.000000', INTERVAL"
            " TIMESTAMPDIFF(SECOND, DATE '0001-01-01', `ts`) SECOND)",
        ),
        (
            'date_trunc("week", ts)',
            "DATE_ADD(TIMESTAMP '0001-01-01 00:00:00.000000', INTERVAL"
            f" CASE WHEN DATE(`ts`) < DATE '1000-01-06' THEN {_mysql_raise(7)}"
            " ELSE TIMESTAMPDIFF(WEEK, DATE '0001-01-01', `ts`) END WEEK)",
        ),
        (
            'date_trunc("week", d)',
            "DATE_ADD(DATE '0001-01-01', INTERVAL"
            f" CASE WHEN DATE(`d`) < DATE '1000-01-06' THEN {_mysql_raise(6)}"
            " ELSE TIMESTAMPDIFF(WEEK, DATE '0001-01-01', `d`) END WEEK)",
        ),
    ],
)
def test_mysql_spells_each_call(tmp_path: Path, form: str, sql: str) -> None:
    emitted = time_forms.file_sql(tmp_path, "mysql", time_forms.body(form))
    assert emitted.endswith(f"`id` AS `id`,\n    {sql} AS `v`\nFROM `rows`")


def test_a_mysql_file_refuses_a_unit_that_repeats_a_truncation(tmp_path: Path) -> None:
    """The new units read their value once, or again without its guard; a month
    or a year repeats it whole, so another truncation in it stays refused."""

    def emitted(form: str) -> Any:
        text = time_forms.file_text("mysql", time_forms.body(form))
        return emit_sql(tmp_path, text, "mysql", "--format", "json").json

    for unit in ("quarter", "week", "second"):
        assert emitted(f'date_trunc("{unit}", date_trunc("week", ts))')["artifacts"]
    refused = emitted('date_trunc("month", date_trunc("week", ts))')
    (diagnostic,) = refused["diagnostics"]
    assert diagnostic["message"].endswith(
        "MySQL function date_trunc with unit month repeats its value,"
        " which must not hold another date_trunc"
    )


# DuckDB's own dates go far past both ends of Pietto's, and a month count is
# 32 bits wide there.
@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("quarter(d)", 'quarter("c2")'),
        ("weekday(ts)", '(isodow("c1") - 1)'),
        ("day_of_year(d)", 'dayofyear("c2")'),
        ("iso_year(ts)", 'isoyear("c1")'),
        ("iso_week(d)", 'weekofyear("c2")'),
        ("second(ts)", 'second("c1")'),
        ("microsecond(ts)", '(microsecond("c1") % 1000000)'),
        (
            "months_between(d, dn)",
            '(datediff(\'month\', "c2", "c5") - CASE WHEN "c2"'
            ' + to_months(CAST(datediff(\'month\', "c2", "c5") AS INTEGER))'
            ' > "c5" THEN 1 ELSE 0 END)',
        ),
        (
            "add_months(ts, n)",
            '("c1" + to_months(CAST(CASE WHEN'
            ' year("c1") * 12 + month("c1") + CAST("c3" AS HUGEINT)'
            " NOT BETWEEN 12001 AND 120000"
            ' OR "c1" + to_months(CAST("c3" % 108000 AS INTEGER))'
            " > TIMESTAMP '9999-12-31 23:59:59.499999'"
            f" THEN error('{LATE_TIME}') ELSE \"c3\" % 108000 END AS INTEGER)))",
        ),
        ('date_trunc("quarter", ts)', "date_trunc('quarter', \"c1\")"),
        ('date_trunc("quarter", d)', "CAST(date_trunc('quarter', \"c2\") AS DATE)"),
        ('date_trunc("second", ts)', "date_trunc('second', \"c1\")"),
        (
            'date_trunc("week", ts)',
            "CASE WHEN \"c1\" < TIMESTAMP '1000-01-06 00:00:00'"
            f" THEN error('{LATE_TIME}') ELSE date_trunc('week', \"c1\") END",
        ),
        (
            'date_trunc("week", d)',
            "CASE WHEN \"c2\" < DATE '1000-01-06'"
            f" THEN error('{LATE}') ELSE CAST(date_trunc('week', \"c2\") AS DATE) END",
        ),
    ],
)
def test_duckdb_spells_each_call(tmp_path: Path, form: str, sql: str) -> None:
    document = time_forms.project(tmp_path / "p", "duckdb", time_forms.body(form))
    assert document["sql"] == (
        f'SELECT "c0" AS "id", {sql} AS "v" FROM temp.main."pietto_arrow_0"'
    )


def _sqlite_months(value: str) -> str:
    return (
        f"CAST(SUBSTR({value}, 1, 4) AS INTEGER) * 12"
        f" + CAST(SUBSTR({value}, 6, 2) AS INTEGER)"
    )


def _sqlite_raise(text: str) -> str:
    return f"THEN json_extract('{{}}', '{text}') ELSE"


# SQLite's own functions round a time to milliseconds, so they read the date
# alone; `floor` takes a day past the end of a month to its last day.
@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("quarter(d)", "(CAST(SUBSTR(`d`, 6, 2) AS INTEGER) + 2) / 3"),
        ("weekday(ts)", "CAST(STRFTIME('%u', SUBSTR(`ts`, 1, 10)) AS INTEGER) - 1"),
        ("day_of_year(d)", "CAST(STRFTIME('%j', SUBSTR(`d`, 1, 10)) AS INTEGER)"),
        ("iso_year(ts)", "CAST(STRFTIME('%G', SUBSTR(`ts`, 1, 10)) AS INTEGER)"),
        ("iso_week(d)", "CAST(STRFTIME('%V', SUBSTR(`d`, 1, 10)) AS INTEGER)"),
        ("second(ts)", "CAST(SUBSTR(`ts`, 18, 2) AS INTEGER)"),
        ("microsecond(ts)", "CAST(SUBSTR(`ts`, 21, 6) AS INTEGER)"),
        ("year(d)", "CAST(SUBSTR(`d`, 1, 4) AS INTEGER)"),
        ("date_of(ts)", "SUBSTR(`ts`, 1, 10)"),
        (
            "months_between(ts, tn)",
            f"{_sqlite_months('`tn`')} - {_sqlite_months('`ts`').replace(' + ', ' - ')}"
            " - (DATE(SUBSTR(`tn`, 1, 8) || SUBSTR(`ts`, 9, 2), 'floor')"
            " || SUBSTR(`ts`, 11) > `tn` || '')",
        ),
        (
            "add_months(d, n)",
            f"DATE(`d`, CASE WHEN {_sqlite_months('`d`')} + `n`"
            f" NOT BETWEEN 12001 AND 120000 {_sqlite_raise(LATE)}"
            " `n` END || ' months', 'floor')",
        ),
        (
            "add_months(ts, n)",
            f"DATE(SUBSTR(`ts`, 1, 10), CASE WHEN {_sqlite_months('`ts`')} + `n`"
            " NOT BETWEEN 12001 AND 120000"
            f" - (SUBSTR(`ts`, 9) > '31 23:59:59.499999') {_sqlite_raise(LATE_TIME)}"
            " `n` END || ' months', 'floor') || SUBSTR(`ts`, 11)",
        ),
        (
            'date_trunc("quarter", ts)',
            "SUBSTR(`ts`, 1, 5) || SUBSTR('01040710',"
            " (CAST(SUBSTR(`ts`, 6, 2) AS INTEGER) + 2) / 3 * 2 - 1, 2)"
            " || '-01 00:00:00.000000'",
        ),
        ('date_trunc("month", d)', "SUBSTR(`d`, 1, 7) || '-01'"),
        ('date_trunc("day", d)', "SUBSTR(`d`, 1, 10)"),
        ('date_trunc("minute", ts)', "SUBSTR(`ts`, 1, 16) || ':00.000000'"),
        ('date_trunc("second", ts)', "SUBSTR(`ts`, 1, 19) || '.000000'"),
        (
            'date_trunc("week", ts)',
            f"CASE WHEN `ts` < '1000-01-06' {_sqlite_raise(LATE_TIME)}"
            " DATE(SUBSTR(`ts`, 1, 10), '-6 days', 'weekday 1')"
            " || ' 00:00:00.000000' END",
        ),
        (
            'date_trunc("week", d)',
            f"CASE WHEN `d` < '1000-01-06' {_sqlite_raise(LATE)}"
            " DATE(SUBSTR(`d`, 1, 10), '-6 days', 'weekday 1') END",
        ),
    ],
)
def test_sqlite_spells_each_call_alike_in_a_file_and_a_project(
    tmp_path: Path, form: str, sql: str
) -> None:
    query = time_forms.body(form)
    file = time_forms.file_sql(tmp_path, "sqlite", query)
    assert file.replace("`rows`.", "") == (
        f"SELECT\n    `id` AS `id`,\n    {sql} AS `v`\nFROM `rows`"
    )
    project = time_forms.project(tmp_path / "p", "sqlite", query)["sql"]
    assert project.replace("`s0`.", "") == (
        f"SELECT `id` AS `id`, {sql} AS `v` FROM `main`.`rows` AS `s0`"
    )


def test_an_or_with_a_count_of_months_finds_its_rows_by_two_indexes(
    tmp_path: Path,
) -> None:
    """SQLite 3.53.2 looks for none in an `or` in which it sees a COLLATE. The moved time is compared
    by its bytes without one, whatever collation the file gives the column."""
    query = (
        "    from rows\n    where id == 5 or n == 7 and months_between(ts, tn) == 1\n"
        "    select id\n"
    )
    for sql in (
        time_forms.file_sql(tmp_path, "sqlite", query),
        time_forms.project(tmp_path / "p", "sqlite", query)["sql"],
    ):
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.create_collation("falling", lambda a, b: (a < b) - (a > b))
            connection.execute(
                "CREATE TABLE rows (id INTEGER PRIMARY KEY, n INTEGER,"
                " ts TEXT, tn TEXT COLLATE falling)"
            )
            connection.execute("CREATE INDEX counts ON rows (n)")
            connection.executemany(
                "INSERT INTO rows VALUES (?, 7, '2024-01-15 10:00:00.000000', ?)",
                [
                    (day, f"2024-02-{day} {hour:02}:00:00.000000")
                    for day, hour in ((14, 11), (15, 9), (16, 11))
                ],
            )
            plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
            assert any("MULTI-INDEX OR" in step[3] for step in plan), plan
            assert connection.execute(sql).fetchall() == [(16,)]


def test_a_sqlite_file_compares_a_text_literal_as_the_value_it_spells(
    tmp_path: Path,
) -> None:
    """SQLite compares text, so a literal takes the columns' one spelling."""

    def emitted(condition: str) -> Any:
        query = f"    from rows\n    where {condition}\n    select id\n"
        text = time_forms.file_text("sqlite", query)
        return emit_sql(tmp_path, text, "sqlite", "--format", "json").json

    for condition, sql in (
        ('ts > "2024-02-29 23:59:59.5"', "`ts` > '2024-02-29 23:59:59.500000'"),
        ('"2024-02-29" == d', "'2024-02-29' = `d`"),
        (
            '"2024-01-01 00:00:00" <= ts <= tn',
            "`ts` BETWEEN '2024-01-01 00:00:00.000000' AND `tn`",
        ),
        (
            'tn in (ts, "2024-01-01 00:00:00")',
            "`tn` IN (`ts`, '2024-01-01 00:00:00.000000')",
        ),
        (
            'same_value(tn, "2024-01-01 00:00:00")',
            "`tn` IS NOT DISTINCT FROM '2024-01-01 00:00:00.000000'",
        ),
    ):
        (artifact,) = emitted(condition)["artifacts"]
        assert artifact["sql"].replace("`rows`.", "").endswith(f"WHERE {sql}")
    for field, text, tag, form in (
        ("d", "2024-2-29", "Date", "YYYY-MM-DD"),
        ("ts", "2024-01-01T00:00:00", "Timestamp", "YYYY-MM-DD HH:MM:SS[.ffffff]"),
        ("ts", "2024-01-01", "Timestamp", "YYYY-MM-DD HH:MM:SS[.ffffff]"),
    ):
        (diagnostic,) = emitted(f'{field} == "{text}"')["diagnostics"]
        assert (diagnostic["code"], diagnostic["message"].split(". ", 1)[1]) == (
            "PIE-B1000",
            f"SQLite single-file SQL compares a {tag} with a Text literal only in the"
            f' form {form}, from the year 1000 to 9999; "{text}" spells no such {tag}',
        )
    (diagnostic,) = emitted("ts > d")["diagnostics"]
    assert diagnostic["message"].endswith(
        "compares only values of one type; this comparison has Timestamp and Date"
    )


# A call reads its value again without that value's guard, which its first read
# holds: each step adds one failure text, and the SQL never doubles.
@pytest.mark.parametrize(
    ("dialect", "mode"),
    [
        (dialect, mode)
        for dialect in ("postgres", "mysql", "sqlite", "duckdb")
        for mode in ("file", "project")
        if (dialect, mode) != ("duckdb", "file")
    ],
)
@pytest.mark.parametrize(
    ("step", "guards"),
    [
        ("add_months({}, n)", 1),
        ('date_trunc("week", add_months({}, n))', 2),
        ('date_trunc("quarter", add_months({}, n))', 1),
    ],
)
def test_no_guard_of_a_nested_call_is_repeated(
    tmp_path: Path, dialect: str, mode: str, step: str, guards: int
) -> None:
    def emitted(depth: int) -> str:
        form = "ts"
        for _ in range(depth):
            form = step.format(form)
        query = time_forms.body(form)
        if mode == "file":
            return time_forms.file_sql(tmp_path, dialect, query)
        return str(time_forms.project(tmp_path / str(depth), dialect, query)["sql"])

    # SQLite reads the text of a value twice, for its date and its time.
    failure = _mysql_raise(7) if dialect == "mysql" else LATE_TIME
    for depth in (1, 2, 4 if dialect == "sqlite" else 8):
        assert emitted(depth).count(failure) == depth * guards


# A server knows a computed GROUP BY key by its text alone, so a second read of
# the key keeps the guards that a second read of another value leaves out.
@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize(
    ("key", "field"),
    (
        ("add_months(ts, n)", "ts"),
        ('date_trunc("week", ts)', "ts"),
        ('date_trunc("month", add_months(ts, n))', "ts"),
        ('date_trunc("week", d)', "d"),
        ("date_of(add_months(ts, 1))", "d"),
    ),
)
def test_each_read_of_a_group_key_has_its_text(
    tmp_path: Path, dialect: str, key: str, field: str
) -> None:
    reads = [
        "add_months(w, 1)",
        "add_months(add_months(w, 1), 1)",
        'date_trunc("week", w)',
        'coalesce(date_trunc("week", add_months(w, -1)), w)',
        f"months_between(w, max({field}))",
    ]
    if field == "ts":
        reads.append("months_between(date_of(w), date_of(w))")
    for read in reads:
        query = f"    from rows\n    let w = {key}\n    group by w\n"
        query += f"    select w, v = {read}, last = max({field}), c = count()\n"
        query += "    having v == v\n    order by v\n"
        sql = time_forms.file_sql(tmp_path, dialect, query)
        select, _, rest = sql.partition("GROUP BY\n")
        group, having, rest = rest.partition("\nHAVING\n")
        others = re.sub(
            r'MAX\(["`]\w+["`]\)', "", (select + rest).replace(group.strip(), "")
        )
        assert having and not re.search(r'["`](ts|d)["`]', others), read


# A key of any other kind that reads such a key is one text too: its read of the
# first key has the guards that its GROUP BY item has, no more.
@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize(("field", "other"), (("ts", "tn"), ("d", "dn")))
@pytest.mark.parametrize(
    "second",
    (
        "months_between(w, {other})",
        "months_between(w, {other}) + 1",
        "coalesce(add_months(w, 1), {other})",
        "add_months(w, 1) if n > 0 else w",
        "add_months(w, 1) > {field}",
    ),
)
def test_a_group_key_that_reads_another_has_one_text(
    tmp_path: Path, dialect: str, field: str, other: str, second: str
) -> None:
    second = second.format(field=field, other=other)
    for shown in ("w, s", "s", "s, v = add_months(w, 2)"):
        sql = time_forms.file_sql(
            tmp_path,
            dialect,
            f'    from rows\n    let w = date_trunc("week", {field})\n'
            f"    let s = {second}\n    group by w, s\n"
            f"    select {shown}, c = count()\n    order by s\n",
        )
        select, _, rest = sql.partition("GROUP BY\n")
        group, _, order = rest.partition("\nORDER BY\n")
        first, whole = group.strip().split(",\n    ")
        others = (select + order).replace(whole, "").replace(first, "")
        assert whole in select and first in whole
        assert not re.search(r'["`](ts|tn|d|dn|n)["`]', others), shown


@pytest.mark.parametrize(
    "query",
    [
        '    from rows\n    where date_trunc("week", ts) == ts and weekday(d) < 5\n    select id\n',
        '    from rows\n    let w = date_trunc("week", ts)\n    group by w\n    select w, c = count()\n',
        "    from rows\n    let k = months_between(d, dn)\n    group by n\n    select n, most = max(k)\n",
        "    from rows\n    let y = iso_year(d)\n    let w = iso_week(d)\n    select id, y, w\n    order by y desc, w, id\n",
        "    from rows\n    let q = quarter(ts)\n    select:\n        r = row_number() window(partition by q order by id)\n",
        "    from rows\n    where day_of_year(d) in (1, 366)\n    select id\n",
        "    from rows\n    select v = add_months(now(), 1), w = months_between(ts, now())\n",
    ],
    ids=("where", "group", "aggregate", "order", "window", "in", "clock"),
)
def test_projects_admit_the_calls_in_each_position(tmp_path: Path, query: str) -> None:
    for dialect in ("postgres", "mysql"):
        for policy in ("preserve_literals", "bind_safe_literals"):
            document = time_forms.project(
                tmp_path / dialect / policy, dialect, query, policy
            )
            assert "sql" in document, document["blockers"]


@pytest.mark.parametrize(
    ("target", "query"),
    [
        (
            "duckdb",
            '    from rows\n    let w = date_trunc("week", ts)\n    group by w\n    select w, c = count()\n',
        ),
        (
            "duckdb",
            "    from rows\n    let k = months_between(d, dn)\n    group by n\n    select n, most = max(k)\n",
        ),
        (
            "duckdb",
            "    from rows\n    let y = iso_year(d)\n    let w = iso_week(d)\n    select id, y, w\n    order by y desc, w, id\n",
        ),
        (
            "duckdb",
            "    from rows\n    select id\n    order by quarter(d), add_months(ts, 1) desc, id\n",
        ),
        (
            "duckdb",
            "    from rows\n    select:\n        r = row_number() window(partition by quarter(ts) order by id)\n",
        ),
        (
            "duckdb",
            "    from rows\n    select v = add_months(now(), 1), w = months_between(ts, now())\n",
        ),
        ("duckdb", "    from rows\n    select v = quarter(d) * 10 + weekday(d)\n"),
        (
            "sqlite",
            '    from rows\n    where date_trunc("week", ts) == ts and weekday(d) < 5\n    select id\n',
        ),
        (
            "sqlite",
            "    from rows\n    where day_of_year(d) in (1, 366)\n    select id\n",
        ),
        (
            "sqlite",
            "    from rows\n    select v = quarter(d) * 10 + weekday(d), w = year(d) * 100\n",
        ),
        (
            "sqlite",
            "    from rows\n    select id\n    order by quarter(d) * 10 + weekday(d), id\n",
        ),
        ("sqlite", "    from rows\n    select v = add_months(d, None)\n"),
        (
            "sqlite",
            "    from rows\n    group by n\n    select n, k = months_between(min(d), max(d)) * 2\n",
        ),
    ],
    ids=(
        "duckdb-group",
        "duckdb-aggregate",
        "duckdb-order",
        "duckdb-order-key",
        "duckdb-window",
        "duckdb-clock",
        "duckdb-arithmetic",
        "sqlite-where",
        "sqlite-in",
        "sqlite-arithmetic",
        "sqlite-order-key",
        "sqlite-none",
        "sqlite-over-aggregates",
    ),
)
def test_embedded_projects_admit_the_calls_where_they_admit_a_year(
    tmp_path: Path, target: str, query: str
) -> None:
    document = time_forms.project(tmp_path / "project", target, query)
    assert "sql" in document, document["blockers"]


# A server writes a table's column into each read of it, unless the table stays
# apart, so a table between the calls has to be stored. A call reads it five times
# on PostgreSQL and three times on MySQL.
@pytest.mark.parametrize(("dialect", "calls"), [("postgres", 4), ("mysql", 7)])
@pytest.mark.parametrize("mode", ("file", "project"))
@pytest.mark.parametrize(
    ("clauses", "apart"),
    [("", False), ("    order by id\n    limit 1000\n", True)],
    ids=("merged", "apart"),
)
def test_a_chain_of_months_between_has_one_of_its_tables_kept_apart(
    tmp_path: Path, dialect: str, calls: int, mode: str, clauses: str, apart: bool
) -> None:
    step = "    from {}\n    select id, ts, tn, a = months_between(add_months(ts, {}), tn)\n"
    entry, source, months = "", "rows", "n"
    for number in range(calls - 1):
        entry += f"table t{number}:\n{step.format(source, months)}{clauses}\n"
        source, months = f"t{number}", "a"
    query, entry = step.format(source, months), entry + "query result:"
    if mode == "file":
        text = time_forms.file_text(dialect, query, entry)
        emitted = emit_sql(tmp_path, text, dialect, "--format", "json")
        assert emitted.codes == []
        sql = emitted.json["artifacts"][-1]["sql"]
    else:
        sql = time_forms.project(tmp_path, dialect, query, entry=entry)["sql"]
    kept = {"postgres": "__pietto_apart", "mysql": "LIMIT 18446744073709551615"}
    assert (kept[dialect] not in sql) == apart
