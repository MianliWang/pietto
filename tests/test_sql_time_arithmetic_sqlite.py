"""`Duration` in SQLite projects and single files: the SQL of each call and operator, what
it reads, and its type. `tests/test_sql_sqlite_native.py` runs the forms."""

from __future__ import annotations

from pathlib import Path
import re

import pytest

from _pietto_cli_public import emit_sql
import _pietto_sql_durations as durations
import _pietto_sql_time as time_forms

OVERFLOW = (
    "Pietto Duration overflow: the result is outside -999999999999.999999 to"
    " 999999999999.999999 seconds; filter the rows first"
)
ZERO = "Pietto Duration division by zero: a divisor was 0; divide by nullif(n, 0) to get None"
LATE = (
    "Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31;"
    " filter the rows first"
)
LATE_TIME = (
    "Pietto Timestamp out of range: the result is outside 1000-01-01 to"
    " 9999-12-31 23:59:59.499999; filter the rows first"
)


def _micros(value: str) -> str:
    return (
        f"UNIXEPOCH(SUBSTR({value}, 1, 19)) * 1000000"
        f" + CAST(SUBSTR({value}, 21, 6) AS INTEGER)"
    )


def _guarded(value: str, low: int, high: int, failure: str, result: str) -> str:
    return (
        f"CASE WHEN {value} NOT BETWEEN {low} AND {high}"
        f" THEN json_extract('{{}}', '{failure}') ELSE {result} END"
    )


def _duration(value: str) -> str:
    return _guarded(value, -durations.LONGEST, durations.LONGEST, OVERFLOW, value)


def _written(first: str, micros: str) -> str:
    more = 10**18
    return (
        f"DATETIME(({first} + {more}) / 1000000 - {more // 10**6}, 'unixepoch')"
        f" || '.' || SUBSTR({micros} + {more}, -6)"
    )


def _in_range(micros: str, result: str) -> str:
    return _guarded(micros, -30610224000000000, 253402300799499999, LATE_TIME, result)


def _moved(micros: str) -> str:
    return _in_range(micros, _written(micros, micros))


def _moved_date(seconds: str) -> str:
    result = f"DATE({seconds}, 'unixepoch')"
    return _guarded(seconds, -30610224000, 253402214400, LATE, result)


def _bin(width: int, before: int) -> str:
    seconds = f"(UNIXEPOCH(SUBSTR(`ts`, 1, 19)) + {before}) / {width} * {width}"
    return f"{seconds} - {before}"


def _tenth(micros: str) -> str:
    """The first microsecond of a tenth of a second."""
    first = 30610224000000000
    return f"({micros} + {first}) / 100000 * 100000 - {first}"


DIFFERENCE = (
    f"{_micros('`tn`')} - UNIXEPOCH(SUBSTR(`ts`, 1, 19)) * 1000000"
    " - CAST(SUBSTR(`ts`, 21, 6) AS INTEGER)"
)
DAYS_BETWEEN = "(UNIXEPOCH(`dn`) - UNIXEPOCH(`d`)) * 1000000"
WEEK = _bin(604800, 30610396800)
# `ts + hours(1)` in microseconds: with its check, as the first read of a value, and without.
LATER = f"{_micros('`ts`')} + (1 * 3600000000)"
CHECKED = f"({_in_range(LATER, LATER)})"
TWICE = f"({LATER}) - (2 * 86400000000)"


def _nearest(quotient: str) -> str:
    """A quotient `q` with its rest `r` over `d`, rounded; `e` and `z` tell a divisor of 0
    and a dividend of None."""
    return (
        "(SELECT CASE WHEN TYPEOF(v) = 'integer' THEN v ELSE json_extract('{}', CASE"
        f" WHEN e AND NOT z THEN '{ZERO}' WHEN v IS NOT NULL THEN '{OVERFLOW}' END) END"
        " FROM (SELECT w + r * 2 / d AS v, e, z FROM (SELECT q AS w, 0 AS p, r AS r, d, e, z"
        f" FROM {quotient}{' LIMIT 1 OFFSET 0)' * 3}"
    )


SPELLED = (
    ("tn - ts", DIFFERENCE),
    ("dn - d", DAYS_BETWEEN),
    ("minutes(30)", "30 * 60000000"),
    ("microseconds(n)", _duration("`n` * 1")),
    ("hours(n)", _duration("`n` * 3600000000")),
    # The bounds of a call reach the Duration that it counts.
    ("days(month(ts))", "(CAST(SUBSTR(`ts`, 6, 2) AS INTEGER)) * 86400000000"),
    # A difference of two Timestamps leaves room for three more.
    ("(tn - ts) + (tn - ts)", f"({DIFFERENCE}) + ({DIFFERENCE})"),
    ("(tn - ts) * 3", f"({DIFFERENCE}) * 3"),
    ("(tn - ts) * n", _duration(f"({DIFFERENCE}) * `n`")),
    ("-(tn - ts)", f"-({DIFFERENCE})"),
    ("abs(tn - ts)", f"ABS({DIFFERENCE})"),
    (
        # The first read of a value runs its check.
        "hours(n) + hours(1)",
        _guarded(
            f"({_duration('`n` * 3600000000')}) + (1 * 3600000000)",
            -durations.LONGEST,
            durations.LONGEST,
            OVERFLOW,
            "(`n` * 3600000000) + (1 * 3600000000)",
        ),
    ),
    ("ts + hours(1)", _moved(f"{_micros('`ts`')} + (1 * 3600000000)")),
    ("ts - hours(1)", _moved(f"{_micros('`ts`')} - (1 * 3600000000)")),
    ("hours(1) + ts", _moved(f"(1 * 3600000000) + {_micros('`ts`')}")),
    ("ts - (tn - ts)", _moved(f"{_micros('`ts`')} - ({DIFFERENCE})")),
    (
        "d + days(1)",
        _moved_date("UNIXEPOCH(`d`) + (1 * 86400000000) / 1000000"),
    ),
    (
        "d - weeks(2)",
        _moved_date("UNIXEPOCH(`d`) - (2 * 604800000000) / 1000000"),
    ),
    (
        "days(1) + d",
        _moved_date("(1 * 86400000000) / 1000000 + UNIXEPOCH(`d`)"),
    ),
    ("tn - ts > minutes(30)", f"({DIFFERENCE}) > (30 * 60000000)"),
    # The microseconds are the units of a Decimal at six places.
    ("total_seconds(tn - ts) > 1.5", f"(+({DIFFERENCE})) > 1500000"),
    ("total_seconds(tn - ts) == n", f"(+({DIFFERENCE})) = (`n` * 1000000)"),
    ("Float(total_seconds(dn - d))", f"CAST((+({DAYS_BETWEEN})) || 'e-6' AS REAL)"),
    # A quarter of an hour begins with 1000-01-01: no bucket starts before it.
    (
        "date_bin(minutes(15), ts)",
        f"DATETIME({_bin(900, 30610224000)}, 'unixepoch') || '.000000'",
    ),
    (
        "date_bin(days(7), ts)",
        f"CASE WHEN {WEEK} < -30610224000"
        f" THEN json_extract('{{}}', '{LATE_TIME}')"
        f" ELSE DATETIME({WEEK}, 'unixepoch') || '.000000' END",
    ),
    (
        "date_bin(milliseconds(100), ts)",
        _written(_tenth(_micros("`ts`")), _tenth(_micros("`ts`"))),
    ),
    # A move, a difference and a bucket count on from the microseconds of a moved time.
    (
        "(ts + hours(1)) - days(2)",
        _guarded(
            f"{CHECKED} - (2 * 86400000000)",
            -30610224000000000,
            253402300799499999,
            LATE_TIME,
            _written(TWICE, TWICE),
        ),
    ),
    (
        "(dn - d) / n",
        _nearest(
            "(SELECT n / d AS q, n % d AS r, d, d = 0 AS e, n IS NULL AS z FROM"
            f" (SELECT ({DAYS_BETWEEN}) AS n, `n` AS d) LIMIT 1 OFFSET 0)"
        ),
    ),
    (
        "tn - (ts + hours(1))",
        f"{_micros('`tn`')} - {CHECKED}",
    ),
    (
        "date_bin(milliseconds(100), ts + hours(1))",
        _written(_tenth(CHECKED), _tenth(f"({LATER})")),
    ),
)


@pytest.mark.parametrize(("form", "sql"), SPELLED)
def test_a_project_spells_each_form(tmp_path: Path, form: str, sql: str) -> None:
    document = time_forms.project(tmp_path / "project", "sqlite", time_forms.body(form))
    assert document["status"] == "VERIFIED", document["blockers"]
    assert f"{sql} AS `v`" in document["sql"].replace("`s0`.", "")


# A Decimal, of which a file has no value.
def _in_files(form: str) -> bool:
    return not any(call in form for call in ("total_seconds", "avg("))


@pytest.mark.parametrize(
    ("form", "sql"),
    [
        *(x for x in SPELLED if _in_files(x[0]) and " / " not in x[0]),
        # A file has no recipe of a Decimal quotient. The first read runs each check inside.
        (
            "hours(n) / m",
            f"CASE WHEN ({_duration('`n` * 3600000000')}) / `m` IS NULL"
            f" THEN json_extract('{{}}', CASE WHEN `m` = 0 AND (`n` * 3600000000)"
            f" IS NOT NULL THEN '{ZERO}' END) ELSE (`n` * 3600000000) / `m`"
            " + (`n` * 3600000000) % `m` * 2 / `m` END",
        ),
        (
            "(dn - d) / -2",
            f"({DAYS_BETWEEN}) / (-2) + ({DAYS_BETWEEN}) % (-2) * 2 / (-2)",
        ),
    ],
)
def test_a_file_spells_each_form_as_a_project(
    tmp_path: Path, form: str, sql: str
) -> None:
    if form.startswith("abs("):
        sql = f"ABS(({DIFFERENCE}))"  # as a file writes that of an Int
    emitted = time_forms.file_sql(tmp_path, "sqlite", time_forms.body(form))
    assert f"    {sql} AS `v`\n" in emitted.replace("`rows`.", "")


@pytest.mark.parametrize("form", durations.FORMS_AND_FAILS)
def test_a_project_states_the_type_of_each_form(tmp_path: Path, form: str) -> None:
    document = time_forms.project(tmp_path / "project", "sqlite", time_forms.body(form))
    assert document["status"] == "VERIFIED", document["blockers"]
    representation = document["columns"][1]["representation"]
    if type(durations.expected(form, durations.MIDDLE)) is int:
        assert document["columns"][1]["logical_type"]["name"] == "Duration"
        assert representation["storage"] == {"kind": "sqlite_integer"}
        assert representation["domain"] == durations.DURATION
    elif form.startswith("total_seconds"):
        assert representation["storage"] == {"kind": "sqlite_decimal_text"}
        assert representation["domain"] == {
            "kind": "decimal",
            "precision": 18,
            "scale": 6,
        }
    else:
        assert representation["domain"]["kind"] in {"date", "timestamp", "bool01"}


CLAUSES = (
    "    where tn - ts > minutes(30)\n    select id\n",
    "    let w = tn - ts\n    group by w\n    select w, c = count(), s = sum(n)\n",
    "    group by m\n    select m, s = sum(tn - ts), a = min(tn - ts), b = max(tn - ts)\n",
    "    group by m\n    select m, s = sum(tn - ts)\n    having s > minutes(30)\n",
    "    group by m\n    select m, s = max(ts) - min(ts)\n",
    "    let w = tn - ts\n    select id, w\n    order by w desc, id\n",
    "    select distinct:\n        w = dn - d\n",
    "    let w = tn - ts\n    select:\n        id\n"
    "        s = sum(w) window(partition by m order by id)\n"
    "        p = lag(w) window(partition by m order by id)\n"
    "        c = count(w) window(order by w)\n",
    "    let w = tn - ts\n    where w in (hours(1), days(1)) or w is None\n    select id\n",
    "    select id, w = coalesce(tn - ts, hours(0)), v = hours(1) if m == 0 else None\n",
    "    select id, w = nullif(tn - ts, hours(0)), v = same_value(tn - ts, hours(1))\n",
    "    select k = count(tn - ts), v = sum((tn - ts) * 2)\n",
    "    let w = date_bin(hours(1), ts)\n    group by w\n    select w, c = count()\n",
    "    let s = total_seconds(tn - ts)\n    where s > 1.5 or s is None\n"
    "    group by s\n    select s, c = count()\n    order by s\n",
    "    group by m\n    select m, s = total_seconds(sum(tn - ts))\n    having s > 0.5\n",
    "    group by m\n    select m, a = total_seconds(sum(tn - ts)) / count(tn - ts)\n",
    "    select id, a = round(total_seconds(tn - ts) / 3600, 2)\n",
    "    let s = total_seconds(tn - ts)\n"
    "    select id, t = sum(s) window(partition by m order by id)\n",
    "    group by m\n    select m, a = avg(tn - ts), b = avg(tn - ts if n > 0 else None)\n",
    "    group by m\n    select m, a = total_seconds(avg(tn - ts)) * 2, b = avg(tn - ts) / -3\n",
    "    group by m\n    select m, a = avg(tn - ts)\n    having a > hours(1)\n    order by a\n",
    "    let w = (tn - ts) / id\n    group by w\n    select w, a = sum(tn - ts) / count(n)\n",
    "    let w = tn - ts\n    select:\n        id\n"
    "        a = avg(w) window(partition by m order by id)\n"
    "        b = avg(w) window(order by id rows between 2 preceding and current row)\n",
)


def test_a_file_divides_the_sum_and_the_count_of_a_group(tmp_path: Path) -> None:
    """The way to an average, in a group and over a window."""
    for query in (
        "    group by m\n    select m, a = sum(tn - ts) / count(), b = max(tn - ts) / count(n)\n",
        "    let w = tn - ts\n    select:\n        id\n        a = sum(w) window(order by id)"
        " / count(w) window(order by id)\n",
    ):
        sql = time_forms.file_sql(tmp_path, "sqlite", f"    from rows\n{query}")
        assert ZERO in sql and "FROM (SELECT" not in sql


@pytest.mark.parametrize("query", CLAUSES)
def test_a_duration_stands_in_each_clause(tmp_path: Path, query: str) -> None:
    document = time_forms.project(
        tmp_path / "project", "sqlite", f"    from rows\n{query}"
    )
    assert document["status"] == "VERIFIED", document["blockers"]


# Only projects have a `select distinct`.
@pytest.mark.parametrize(
    "query", [q for q in CLAUSES if "distinct" not in q and _in_files(q)]
)
def test_a_duration_stands_in_each_clause_of_a_file(tmp_path: Path, query: str) -> None:
    assert time_forms.file_sql(tmp_path, "sqlite", f"    from rows\n{query}")


# A group shows the value of a key, which a move that counts on from microseconds has not.
KEYS = """    from rows
    let later = ts + hours(m)
    let wait = tn - later
    group by {}
    select:
        {}
        next = later + hours(1)
        waited = tn - later
"""


def test_a_group_reads_the_moved_time_that_is_its_key(tmp_path: Path) -> None:
    keys = KEYS.replace("waited = tn - later", "c = count()").format("later", "later")
    sql = time_forms.file_sql(tmp_path, "sqlite", keys)
    key, _, rest = sql.removeprefix("SELECT\n    ").partition(" AS `later`,\n    ")
    # The next hour reads the text of the key, twice for its check and four times for its value.
    assert rest.count(f"SUBSTR(({key}), 1, 19)") == 1
    assert sql.endswith(f"GROUP BY\n    {key}")
    # Beside a key that holds it, the moved time in the other key counts on.
    sql = time_forms.file_sql(
        tmp_path,
        "sqlite",
        KEYS.format("wait", "wait")
        .replace("next = later", "x = wait")
        .replace("waited = tn - later", "c = count()"),
    )
    assert "DATETIME(" not in sql


READERS = (
    ("inner join other on other.w == spans.w", "ON `other`.`w` = `spans`.`w`"),
    (
        "left join other on other.w < spans.w and other.w > hours(1)",
        "ON (`other`.`w` < `spans`.`w`) AND (`other`.`w` > (1 * 3600000000))",
    ),
)


@pytest.mark.parametrize(("join", "test"), READERS)
def test_a_join_of_a_file_compares_durations(
    tmp_path: Path, join: str, test: str
) -> None:
    query = (
        f"    from spans\n    let other = spans\n    {join}\n"
        "    select id = spans.id, k = other.id\n"
    )
    sql = time_forms.file_sql(tmp_path, "sqlite", query, _SPANS)
    assert test in sql
    # An index over a computed column finds an INTEGER only by an integer affinity.
    if "==" in join:
        assert " AS INTEGER) AS `w`" in sql and "AS TEXT)" not in sql


_SPANS = "table spans:\n    from rows\n    select id, w = tn - ts\n\nquery result:"


def test_a_reader_knows_the_bounds_of_a_duration(tmp_path: Path) -> None:
    # Two Dates are at most 9,000 years apart, so three of these need no check.
    document = time_forms.project(
        tmp_path / "project",
        "sqlite",
        "    from spans\n    group by m\n"
        "    select m, c = count_distinct(w), v = max(w) * 3, s = sum(w)\n",
        entry="table spans:\n    from rows\n    select m, w = dn - d\n\nquery result:",
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count(OVERFLOW) == 1
    names = [column["logical_type"]["name"] for column in document["columns"]]
    assert names == ["Int", "Int", "Duration", "Duration"]


def test_an_average_and_a_quotient_state_their_type_and_bounds(tmp_path: Path) -> None:
    # Two Dates are at most 9,000 years apart, and no average or quotient is longer.
    document = time_forms.project(
        tmp_path / "project",
        "sqlite",
        "    from means\n    select id, v = a * 3, b, c = q * 3\n",
        entry="table means:\n    from rows\n    let w = dn - d\n"
        "    select:\n        id\n        a = avg(w) window(order by id)\n"
        "        b = avg(w) window(partition by m)\n        q = w / m\n\nquery result:",
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    kinds = [column["representation"]["domain"] for column in document["columns"][1:]]
    assert kinds == [durations.DURATION] * 3
    # The guards of the three roundings, none around a product.
    assert document["sql"].count(OVERFLOW) == 3


def test_a_chain_of_moves_stays_small(tmp_path: Path) -> None:
    units = ("weeks", "days", "hours", "minutes", "seconds", "milliseconds")
    form = "ts" + "".join(f" + {unit}(n)" for unit in units * 2)
    document = time_forms.project(tmp_path / "project", "sqlite", time_forms.body(form))
    assert document["status"] == "VERIFIED", document["blockers"]
    assert len(document["sql"]) < 30_000
    assert len(time_forms.file_sql(tmp_path, "sqlite", time_forms.body(form))) < 30_000


def test_a_bucket_takes_its_width_and_origin_from_lets(tmp_path: Path) -> None:
    named = '    let w = hours(1) + minutes(30)\n    let o = "2024-01-01 00:10:00"\n'
    queries = (
        f"    from rows\n{named}    select v = date_bin(w, ts, o)\n",
        "    from rows\n    select v = date_bin(hours(1) + minutes(30), ts,"
        ' "2024-01-01 00:10:00")\n',
    )
    documents = [
        time_forms.project(tmp_path / str(at), "sqlite", query)
        for at, query in enumerate(queries)
    ]
    assert [document["status"] for document in documents] == ["VERIFIED"] * 2
    named_sql, written_sql = (document["sql"] for document in documents)
    # A stage holds the time alone, not the values of the names.
    stage, _, query = named_sql.partition(") SELECT ")
    assert stage == "WITH `q0` AS (SELECT `s0`.`ts` AS `c0` FROM `main`.`rows` AS `s0`"
    query = f"SELECT {query}".replace("`c0`", "`ts`").replace("`q0`", "`main`.`rows`")
    assert query == written_sql
    named_sql, written_sql = (
        time_forms.file_sql(tmp_path, "sqlite", query) for query in queries
    )
    assert named_sql == written_sql


JOINS = (
    ("inner join other on other.w == spans.w", "`s1`.`c1` = `s0`.`c1`"),
    (
        "left join other on other.w < spans.w and other.w > hours(1)",
        "(`s1`.`c1` < `s0`.`c1`) AND (`s1`.`c1` > (1 * 3600000000))",
    ),
)


@pytest.mark.parametrize(("join", "test"), JOINS)
def test_a_join_compares_durations(tmp_path: Path, join: str, test: str) -> None:
    document = time_forms.project(
        tmp_path / "project",
        "sqlite",
        f"    from spans\n    let other = spans\n    {join}\n"
        "    select id = spans.id, k = other.id\n",
        entry="table spans:\n    from rows\n    select id, w = tn - ts\n\nquery result:",
    )
    assert document["status"] == "VERIFIED", document
    assert f" ON {test}" in document["sql"]


@pytest.mark.parametrize(
    ("form", "named"),
    (
        ("months_between(late, {})", True),
        ("{} - late", True),
        ("hours(1 if {} > ts else 2) + late", True),
        ("add_months(late, 1 if {} > ts else 2)", True),
        # Beside a None, but not beside a field that is never one.
        ("months_between(tn, add_months({}, n))", True),
        ("months_between(ts, add_months({}, n))", False),
        ("months_between(ts + days(n), add_months({}, n))", True),
        ("add_months(dn, month(add_months({}, n)))", True),
        ("add_months(d, month(add_months({}, n)))", False),
        # The check runs before SQLite reads the subquery, or nothing can fail.
        ("months_between({}, late)", False),
        ("late - {}", False),
        ("late + hours(1 if {} > ts else 2)", False),
        ("months_between(ts, {})", False),
        ("{} - tn", False),
        # A number of microseconds is no NULL past 9999.
        ("{} - (ts + hours(n))", False),
    ),
)
def test_a_check_that_sqlite_would_skip_stands_over_named_operands(
    tmp_path: Path, form: str, named: bool
) -> None:
    form = form.format("(ts if any(o.id == rows.id for o in rows) else tn)")
    form = form.replace("late", "add_months(ts, n)")
    document = time_forms.project(tmp_path / "p", "sqlite", time_forms.body(form))
    assert document["status"] == "VERIFIED", document["blockers"]
    assert (" AS o1)) AS `v`" in document["sql"]) == named


def _sql(tmp_path: Path, project: bool, query: str, entry: str) -> str:
    if not project:
        return time_forms.file_sql(tmp_path, "sqlite", query, entry)
    document = time_forms.project(tmp_path / "p", "sqlite", query, entry=entry)
    assert document["status"] == "VERIFIED", document["blockers"]
    return str(document["sql"])


@pytest.mark.parametrize("project", (False, True), ids=("file", "project"))
@pytest.mark.parametrize(
    ("form", "tested"),
    (
        ("dn - {}", True),
        ("{} - dn", True),
        ("m % 7 + month({})", True),
        # Beside a value that is never None SQLite skips nothing, nor a check without a subquery,
        # or with one that it does not see.
        ("d - {}", False),
        ("7 - month({})", False),
        ("dn - late", False),
        ("dn - asked", False),
    ),
)
def test_the_check_of_a_column_is_tested_first_where_sqlite_would_skip_it(
    tmp_path: Path, form: str, tested: bool, project: bool
) -> None:
    late, asks = "add_months(d, n)", "any(o.id == rows.id for o in rows)"
    entry = (
        "table t:\n    from rows\n    select:\n        id\n        d\n        dn\n        m\n"
        f"        late = {late}\n        asked = {late} if {asks} else d\n\nquery result:"
    )
    form = form.format("(late if any(o.id == t.id for o in rows) else d)")
    query = f"    from t\n    select id, v = {form}\n"
    sql = _sql(tmp_path, project, query, entry)
    assert (" IS NULL) + (" in sql) == tested


@pytest.mark.parametrize("project", (False, True), ids=("file", "project"))
@pytest.mark.parametrize(
    ("length", "other", "stored"),
    # Beside a value that is never None the SQL has no such test.
    ((3, "m", False), (20, "m", True), (20, "id", False)),
)
def test_a_chain_of_such_tests_computes_a_table_once(
    tmp_path: Path, length: int, other: str, stored: bool, project: bool
) -> None:
    """Each table reads the one before it twice, and SQLite would write the first check into the
    last of 20 a million times."""
    tables = (
        "table t0:\n    from rows\n    select id, m, x = month(add_months(d, n))\n\n"
    )
    for at in range(1, length):
        before = f"(x if any(o.id == t{at - 1}.id for o in rows) else 1)"
        tables += (
            f"table t{at}:\n    from t{at - 1}\n"
            f"    select id, m, x = {before} % 5 + {other} % 7\n\n"
        )
    query = f"    from t{length - 1}\n    select id, x\n"
    sql = _sql(tmp_path, project, query, f"{tables}query result:")
    assert ("AS MATERIALIZED" in sql) == stored


def test_two_windows_that_order_by_a_duration_take_one_order(tmp_path: Path) -> None:
    """SQLite sorts once for them, as for an Int: their order names no collation."""

    over = "window(order by w, m)"
    document = time_forms.project(
        tmp_path / "project",
        "sqlite",
        f"    from spans\n    select w, m, a = lag(m) {over}, b = lead(m) {over}\n",
        entry="table spans:\n    from rows\n    select id, m, w = tn - ts\n\n"
        "query result:",
    )
    assert (document["status"], document["diagnostics"]) == ("VERIFIED", [])
    assert (
        document["sql"].count("(ORDER BY `s0`.`c1` ASC NULLS LAST, `s0`.`c0` ASC") == 2
    )


@pytest.mark.parametrize(
    ("step", "staged"),
    (
        # The first query moves a stored time.
        ("ts = ts + hours(1), d, w", 5),
        ("ts = add_months(coalesce(ts, tn), n), d, w", 5),
        ("ts, d = d + days(n), w", 5),
        ("ts, d, w = w + hours(n)", 6),
    ),
)
def test_queries_that_each_move_the_value_before_read_it_once(
    tmp_path: Path, step: str, staged: int
) -> None:
    # SQLite writes a relation into its reader, where each read of a value computes it again.
    queries = "query s0:\n    from rows\n    select id, n, tn, ts, d, w = hours(m)\n\n"
    for last in range(6):
        queries += (
            f"query s{last + 1}:\n    from s{last}\n    select id, n, tn, {step}\n\n"
        )
    moved = step.split(" = ")[0][-2:].strip()
    document = time_forms.project(
        tmp_path / "project",
        "sqlite",
        f"    from s6\n    select id, {moved}\n",
        entry=f"{queries}query result:",
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    # The operation reads the names of its operands, and no column.
    assert len(re.findall(r"\(SELECT [^`]* FROM \(SELECT", document["sql"])) == staged
    # A stored relation would also move the times of rows that a reader leaves out.
    assert " AS MATERIALIZED (" not in document["sql"]


@pytest.mark.parametrize(
    "form",
    (
        'instant(ts, "Asia/Tokyo")',
        # As an Int operation with a None.
        "ts - None",
        "total_seconds(None)",
    ),
)
def test_what_sqlite_does_not_write_is_refused(tmp_path: Path, form: str) -> None:
    query = f"    from rows\n    select v = {form}\n"
    document = time_forms.project(tmp_path / "project", "sqlite", query)
    assert document["status"] == "BLOCKED"
    assert {blocker["code"] for blocker in document["blockers"]} == {"PIE-B1003"}


@pytest.mark.parametrize(
    ("form", "reason"),
    (
        ("total_seconds(tn - ts)", "has no function total_seconds yet"),
        (
            "avg(tn - ts)",
            "has no avg of a Duration yet; write sum(d) / count(d) if count(d) > 0 else None, "
            "which fails where the sum passes 999999999999.999999 seconds",
        ),
        (
            'instant(ts, "UTC") - instant(tn, "UTC")',
            "has no function instant yet",
        ),
    ),
)
def test_what_a_sqlite_file_does_not_write_is_refused(
    tmp_path: Path, form: str, reason: str
) -> None:
    text = time_forms.file_text("sqlite", f"    from rows\n    select v = {form}\n")
    emitted = emit_sql(tmp_path, text, "sqlite", "--format", "json")
    (refusal,) = emitted.json["diagnostics"]
    assert (emitted.code, refusal["code"]) == (1, "PIE-B1000")
    assert refusal["message"].endswith(f". SQLite single-file SQL {reason}")


def test_a_file_writes_an_operation_with_a_none(tmp_path: Path) -> None:
    """As it writes `n + None`; a project refuses both."""
    forms = ("ts - None", "None + hours(1)", "hours(None)", "hours(1) + None")
    sql = time_forms.file_sql(tmp_path, "sqlite", time_forms.body(*forms))
    assert sql.count("NULL") >= len(forms)


def test_a_call_of_a_file_stands_over_a_computed_operand(tmp_path: Path) -> None:
    sql = time_forms.file_sql(
        tmp_path,
        "sqlite",
        "    from late\n    select v = add_months(ts, 1), day = date_of(ts), w = tn - ts\n",
        "table late:\n    from rows\n    select tn, ts = ts + hours(1)\n\nquery result:",
    )
    # Behind the COLLATE SQLite does not see the subquery, which it would skip beside a NULL.
    over = "FROM (SELECT `late`.`ts` AS `o0`)) COLLATE BINARY AS `v`"
    assert (
        "SELECT\n    (SELECT DATE(SUBSTR(`o0`, 1, 10), CASE WHEN" in sql and over in sql
    )
    # A call that reads its operand once stays as it is, and so does a stored column.
    assert "SUBSTR(`late`.`ts`, 1, 10) AS `day`" in sql
    assert "SELECT `late`.`tn` AS `o0`, `late`.`ts` AS `o1`" in sql
    assert "`o0`" not in time_forms.file_sql(
        tmp_path, "sqlite", time_forms.body("add_months(ts, 1)", "tn - ts")
    )


def test_a_check_of_a_file_stands_alone_behind_a_test_of_a_computed_time(
    tmp_path: Path,
) -> None:
    """In a subquery too, but for an operand by which SQLite can find rows."""
    late = "table late:\n    from rows\n    select id, n, m, tn, ts = ts + hours(1)\n\nquery result:"
    first = "late.tn - late.ts < days(30)"
    triple = "CASE TYPEOF(`late`.`n` * 3)"

    def sql(tests: str) -> str:
        query = "    from late\n    let o = rows\n    inner join o on o.id == late.id\n"
        query += f"    where {tests}\n    select id = late.id\n"
        return time_forms.file_sql(tmp_path, "sqlite", query, late)

    alone = sql(f"{first} and o.id == late.n * 3 and not (late.n * 3 > 9)")
    assert f"(`o`.`id` = (SELECT {triple}" in alone
    assert f"NOT ((SELECT {triple}" in alone
    # SQLite must see the subquery of a check; that of the first test alone is hidden.
    assert alone.count(") COLLATE BINARY") == 1
    # A part before it, one without a check and one with such a call stay as they are.
    for tests in (
        f"late.n * 3 < 9 and {first}",
        f"{first} and late.n < 9",
        f"{first} and add_months(late.ts, late.n) > late.tn",
    ):
        assert "(SELECT CASE TYPEOF" not in sql(tests)


def test_a_file_takes_a_count_with_decimal_places(tmp_path: Path) -> None:
    sql = time_forms.file_sql(
        tmp_path, "sqlite", time_forms.body("seconds(1.5)", "d + days(2.0)")
    )
    assert "    1500000 * 1 AS `v`" in sql and "(2 * 86400000000)" in sql


def test_a_set_of_a_file_hands_durations_on(tmp_path: Path) -> None:
    # A later step computes with what the operands computed.
    sql = time_forms.file_sql(
        tmp_path,
        "sqlite",
        "    from both\n    select v = w * 2\n",
        "table a:\n    from rows\n    select w = tn - ts\n\n"
        "table b:\n    from rows\n    select w = hours(m)\n\n"
        "table both:\n    union all a, b\n\nquery result:",
    )
    assert _duration("`o0` * 2") in sql and "UNION ALL" in sql


def test_a_file_reads_no_stored_duration(tmp_path: Path) -> None:
    text = time_forms.file_text("sqlite", "    from rows\n    select v = w * 2\n")
    text = text.replace("    id: Int\n", "    id: Int\n    w: Duration\n")
    emitted = emit_sql(tmp_path, text, "sqlite", "--format", "json")
    (refusal,) = emitted.json["diagnostics"]
    assert refusal["message"].endswith(
        ". a stored column holds no Duration; declare an Int and read it as microseconds(n)"
    )
