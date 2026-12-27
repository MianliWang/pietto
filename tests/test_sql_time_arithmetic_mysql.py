"""`Duration` on MySQL: the SQL of each call and operator in a file and a project,
what it reads, and the type in which a route returns it."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import emit_sql
import _pietto_sql_durations as durations
import _pietto_sql_time as time_forms

FIRST = "TIMESTAMP '1000-01-01 00:00:00.000000'"
SPAN = 284_012_524_799_499_999
DAYS = 3_287_181
LARGEST = 2**63 - 1
# Each failing sum begins with the largest BIGINT less the largest value of its range.
D = LARGEST - durations.LONGEST
T = LARGEST - SPAN
N = LARGEST - DAYS


def _duration(value: str) -> str:
    return f"({D} - ({D} - ({D} + {value} - {D})))"


def _count(value: str, unit: int) -> str:
    past = durations.LONGEST // unit + 1
    clamped = f"CAST(GREATEST(LEAST({value}, {past}), -{past}) AS SIGNED)"
    return _duration(f"({clamped} * {unit})")


def _wide(value: str) -> str:
    # LEAST and GREATEST compute a DECIMAL twice: a chain of products would double at each.
    return _duration(f"CAST({value} AS SIGNED)")


def _moved(microseconds: str) -> str:
    return (
        f"DATE_ADD({FIRST}, INTERVAL {LARGEST} - ({T} + ({SPAN} - ({T} +"
        f" ({microseconds}) - {T}))) MICROSECOND)"
    )


def _moved_date(days: str) -> str:
    return (
        f"DATE_ADD(DATE '1000-01-01', INTERVAL {LARGEST} - ({N} + ({DAYS} - ({N} +"
        f" ({days}) - {N}))) DAY)"
    )


def _nearest(dividend: str, divisor: str) -> str:
    operands = [f"CAST({value} AS DECIMAL(19, 0))" for value in (dividend, divisor)]
    return f"CAST(ROUND(({operands[0]} + 0.0) / {operands[1]}, 0) AS SIGNED)"


TS = f"TIMESTAMPDIFF(MICROSECOND, {FIRST}, `ts`)"
HOUR = "(1 * 3600000000)"
DIFFERENCE = "(0 - TIMESTAMPDIFF(MICROSECOND, `tn`, `ts`))"
DAY = 86_400_000_000
# From 1000-01-01 to the first Monday, 1000-01-06.
MONDAY = 5 * DAY


@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("tn - ts", DIFFERENCE),
        ("dn - d", "(DATEDIFF(`dn`, `d`) * 86400000000)"),
        ("minutes(30)", "(30 * 60000000)"),
        ("microseconds(n)", _count("`n`", 1)),
        ("hours(n)", _count("`n`", 3_600_000_000)),
        # A difference of two Timestamps leaves room for three more.
        ("(tn - ts) + (tn - ts)", f"({DIFFERENCE} + {DIFFERENCE})"),
        ("(tn - ts) * 3", f"({DIFFERENCE} * 3)"),
        ("(tn - ts) * n", _wide(f"CAST({DIFFERENCE} AS DECIMAL(65, 0)) * `n`")),
        (
            "hours(n) + (tn - ts)",
            _duration(f"({_count('`n`', 3_600_000_000)} + {DIFFERENCE})"),
        ),
        # MySQL gives `-x` of a constant below zero as a DECIMAL.
        ("-hours(-1)", "CAST(0 AS SIGNED) - ((-1) * 3600000000)"),
        ("ts + hours(1)", _moved(f"{TS} + {HOUR}")),
        ("hours(1) + ts", _moved(f"{HOUR} + {TS}")),
        ("ts - (tn - ts)", _moved(f"{TS} - {DIFFERENCE}")),
        (
            "d - weeks(2)",
            _moved_date(
                f"DATEDIFF(`d`, DATE '1000-01-01') - (2 * 604800000000) DIV {DAY}"
            ),
        ),
        (
            "days(n) + d",
            _moved_date(
                f"{_count('`n`', DAY)} DIV {DAY} + DATEDIFF(`d`, DATE '1000-01-01')"
            ),
        ),
        (
            "total_seconds(tn - ts)",
            f"CAST({DIFFERENCE} * 0.000001 AS DECIMAL(18, 6))",
        ),
        ("tn - ts > minutes(30)", f"{DIFFERENCE} > (30 * 60000000)"),
        # An hour, a quarter and a day begin with 1000-01-01: no bucket starts before it.
        (
            "date_bin(minutes(15), ts)",
            f"DATE_ADD({FIRST}, INTERVAL {TS} DIV 900000000 * 900000000 MICROSECOND)",
        ),
        ("(tn - ts) / 2", _nearest(DIFFERENCE, "2")),
        # The opposite of the divisor, which fails for 0 alone.
        (
            "(tn - ts) / n",
            _nearest(f"(0 - {DIFFERENCE})", "CAST(1 + ~`n` AS SIGNED)"),
        ),
        (
            "date_bin(days(7), ts)",
            f"DATE_ADD({FIRST}, INTERVAL ({LARGEST} - ({T} + ({SPAN + MONDAY} - {TS})))"
            f" DIV {7 * DAY} * {7 * DAY} + {MONDAY} MICROSECOND)",
        ),
    ],
)
def test_mysql_spells_each_form(tmp_path: Path, form: str, sql: str) -> None:
    emitted = time_forms.file_sql(tmp_path, "mysql", time_forms.body(form))
    one_line = " ".join(emitted.split()).replace("( ", "(").replace(" )", ")")
    assert f"{sql} AS `v`" in one_line


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("form", durations.FORMS_AND_FAILS)
def test_a_project_verifies_each_form_and_states_its_type(
    tmp_path: Path, form: str, policy: str
) -> None:
    document = time_forms.project(
        tmp_path / "project", "mysql", time_forms.body(form), policy
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    representation = document["columns"][1]["representation"]
    value = durations.expected(form, durations.MIDDLE)
    if type(value) is int:
        assert representation["storage"] == {"kind": "my_signed_int"}
        assert representation["domain"] == durations.DURATION
    else:
        assert representation["domain"]["kind"] in {
            "date",
            "timestamp",
            "decimal",
            "bool01",
        }


@pytest.mark.parametrize(
    "step",
    (
        "ts = ts + hours(1), w",
        "ts, w = w + hours(n)",
        "ts, w = w * n",
        "ts, w = w / n",
        "ts = ts - w, w",
        "ts = date_bin(days(7), ts), w",
    ),
)
def test_tables_that_each_move_the_value_before_multiply_nothing(
    tmp_path: Path, step: str
) -> None:
    # MySQL merges the tables: a guard that read its value twice would double at each.
    tables = "table s0:\n    from rows\n    select id, n, ts, w = hours(m)\n"
    for last in range(39):
        tables += f"table s{last + 1}:\n    from s{last}\n    select id, n, {step}\n"
    text = time_forms.file_text(
        "mysql", "    from s39\n    select id, ts, w\n", f"{tables}query result:"
    )
    emitted = emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])


@pytest.mark.parametrize(
    "query",
    (
        "    where tn - ts > minutes(30)\n    select id\n",
        "    let w = tn - ts\n    group by w\n    select w, c = count(), s = sum(n)\n",
        "    group by m\n    select m, s = sum(tn - ts), a = min(tn - ts), b = max(tn - ts)\n",
        "    group by m\n    select m, s = total_seconds(max(ts) - min(ts))\n",
        "    let w = tn - ts\n    select id, w\n    order by w desc, id\n",
        "    let w = tn - ts\n    select:\n        id\n"
        "        s = sum(w) window(partition by m order by id)\n"
        "        p = lag(w) window(partition by m order by id)\n",
        "    let w = tn - ts\n    where w in (hours(1), days(1)) or w is None\n    select id\n",
        "    select id, w = coalesce(tn - ts, hours(0)), v = hours(1) if m == 0 else None\n",
        "    group by m\n    select m, a = avg(tn - ts), b = avg(tn - ts if n > 0 else None)\n",
        "    group by m\n    select m, a = total_seconds(avg(tn - ts)) * 2, b = avg(tn - ts) / -3\n",
        "    group by m\n    select m, a = avg(tn - ts)\n    having a > hours(1)\n    order by a\n",
        "    let w = (tn - ts) / id\n    group by w\n    select w, a = sum(tn - ts) / count(n)\n",
        "    let w = tn - ts\n    select:\n        id\n"
        "        a = avg(w) window(partition by m order by id)\n"
        "        b = avg(w) window(order by id rows between 2 preceding and current row)\n",
    ),
)
def test_a_duration_stands_in_each_clause(tmp_path: Path, query: str) -> None:
    query = f"    from rows\n{query}"
    assert time_forms.file_sql(tmp_path, "mysql", query)
    document = time_forms.project(tmp_path / "project", "mysql", query)
    assert document["status"] == "VERIFIED", document["blockers"]


def test_a_total_and_a_test_of_a_filtered_value_keep_their_guards(
    tmp_path: Path,
) -> None:
    # MySQL tests a reader's conditions before those of the table below: the guard stands
    # under the table's own condition, and the value that takes its place cannot fail.
    text = time_forms.file_text(
        "mysql",
        "    from kept\n    where w > hours(1)\n    group by k\n    select k, t = sum(w)\n",
        "table kept:\n    from rows\n    where n < 100\n"
        "    select k = m, w = hours(n)\nquery result:",
    )
    emitted = emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    sql = emitted.json["artifacts"][-1]["sql"]
    one_line = " ".join(sql.split())
    assert f"{D} + CAST(SUM(" in one_line
    assert f"CASE WHEN (`n` < 100) THEN {_count('`n`', 3_600_000_000)} " in one_line


@pytest.mark.parametrize(
    ("value", "test", "guarded"),
    (
        ("ts + hours(n)", "year(ts) < 9999", "DATE_ADD("),
        ("d + days(m)", "n < 100", "DATE_ADD("),
        ("hours(m)", "n < 100", f"({D} - "),
        ("hours(m) * n", "n < 100", f"({D} - "),
        ("date_bin(days(7), ts)", "n < 100", "DATE_ADD("),
    ),
)
def test_a_project_computes_a_tested_value_for_the_rows_of_its_table(
    tmp_path: Path, value: str, test: str, guarded: str
) -> None:
    """Without the CASE a row that the first table removes ends the statement."""
    entry = (
        f"table kept:\n    from rows\n    where {test}\n    select id, v = {value}\n"
    )
    document = time_forms.project(
        tmp_path,
        "mysql",
        "    from kept\n    where v > v\n    select id\n",
        entry=entry + "query result:",
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    assert f".`kept` THEN {guarded}" in document["sql"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("test", ("one.w == other.w", "same_value(one.w, other.w)"))
def test_a_project_joins_every_row_of_two_tables_by_a_duration(
    tmp_path: Path, target: str, test: str
) -> None:
    entry = (
        "table one:\n    from rows\n    select id, w = tn - ts\n"
        "table other:\n    from rows\n    select id, w = hours(m)\nquery result:"
    )
    query = (
        f"    from one\n    full join other on {test}\n"
        "    select a = one.id, b = other.id\n"
    )
    document = time_forms.project(tmp_path, target, query, entry=entry)
    assert document["status"] == "VERIFIED", document["blockers"]
    join = " FULL JOIN " if target == "postgres" else " UNION ALL SELECT "
    assert join in document["sql"]
    # PostgreSQL runs no FULL JOIN by IS NOT DISTINCT FROM.
    assert " IS NOT DISTINCT FROM " not in document["sql"]


def test_a_chosen_duration_is_none_without_its_row(tmp_path: Path) -> None:
    """MySQL makes the JOIN an inner one for the condition, which it does not through an IF."""
    entry = (
        "table spans:\n    from rows\n"
        "    select id, w = tn - ts if n > 0 else hours(m)\nquery result:"
    )
    query = (
        "    from rows\n    left join spans on rows.id == spans.id\n"
        "    where spans.w > hours(1)\n    select id = rows.id, w = spans.w\n"
    )
    document = time_forms.project(tmp_path, "mysql", query, entry=entry)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert "LEFT JOIN" in document["sql"]
    assert "IF(" not in document["sql"]


_STORED = {
    "group by v": "    group by v\n    select v, m = max(m)\n",
    "window": "    select v, m, r = count() window(partition by v)\n",
}


@pytest.mark.parametrize("below", (None, "group by v", "window"))
@pytest.mark.parametrize("stored", ("group by v", "window", "union all"))
@pytest.mark.parametrize("value", ("hours(n)", "n * 1000", "+hours(n)"))
@pytest.mark.parametrize(
    ("test", "written"),
    (
        ("{v} is None or {v} < {v}", "<=> NULL"),
        ("not ({v} is not None) or {v} < {v}", "NOT"),
        ("(+{v} is None) == False", "<=> NULL"),
    ),
)
def test_a_test_for_none_of_a_value_that_can_fail_waits_for_a_row(
    tmp_path: Path, below: str | None, stored: str, value: str, test: str, written: str
) -> None:
    """Behind an outer JOIN MySQL computes the value of a pushed `v IS NULL` while it plans, for
    whatever row the open table holds, also through several stored tables. `m`, which it cannot
    fail to compute, keeps the plain test."""
    entry = (
        f"table a:\n    from rows\n    where n < 100\n    select id, m, v = {value}\n"
    )
    source = "a"
    if below is not None:
        source = "a2"
        entry += (
            f"table a1:\n    from a\n{_STORED[below]}"
            "table a2:\n    from rows\n    left join a1 on a1.m == rows.id\n"
            "    where a1.v > a1.v\n    select m = rows.m, v = a1.v\n"
        )
    if stored == "union all":
        entry += "".join(
            f"table {name}:\n    from {source}\n    where m > {least}\n    select v, m\n"
            for least, name in enumerate(("b1", "b2"))
        )
        entry += "table b:\n    union all b1, b2\n"
    else:
        entry += f"table b:\n    from {source}\n{_STORED[stored]}"
    entry += "table c:\n    from b\n    select k = m, w = v\nquery result:"
    query = (
        "    from rows\n    left join c on c.k == rows.id\n"
        f"    where ({test.format(v='c.w')}) and c.w > c.w and (c.k is None or c.k < 9)\n"
        "    select id = rows.id\n"
    )
    emitted = time_forms.file_text("mysql", query, entry)
    result = emit_sql(tmp_path, emitted, "mysql", "--format", "json")
    assert result.code == 0, result.json["diagnostics"]
    document = time_forms.project(tmp_path / "project", "mysql", query, entry=entry)
    assert document["status"] == "VERIFIED", document["blockers"]
    texts = [result.json["artifacts"][-1]["sql"], document["sql"]]
    if stored == "union all":
        # MySQL pushes nothing into the union of a file, which ends in a LIMIT.
        assert "<=> NULL" not in texts[0]
        assert f"LIMIT {2**64 - 1}" in texts.pop(0)
    for sql in texts:
        tests = sql.rsplit("LEFT JOIN", 1)[1].split("WHERE", 1)[1]
        assert tests.count("<=> NULL") == 1
        assert written in tests[: tests.index("<=> NULL") + len("<=> NULL")]
        assert tests.count("IS NULL") == 1
        assert "IS NOT NULL" not in tests


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("value", ("hours(n)", "n * 1000"))
@pytest.mark.parametrize("operands", ("u1, u2", "u2, u1"))
@pytest.mark.parametrize(
    ("operator", "written", "other"),
    (
        ("union all", "<=> NULL", "IS NULL"),
        ("union distinct", "<=> NULL", "IS NULL"),
        # It ends in a LIMIT, into which MySQL moves no condition.
        ("except all", "IS NULL", "<=> NULL"),
    ),
)
@pytest.mark.parametrize("last", ("u", "g"))
def test_a_project_tests_a_value_of_a_union_for_none_without_a_join(
    tmp_path: Path,
    policy: str,
    value: str,
    operands: str,
    operator: str,
    written: str,
    other: str,
    last: str,
) -> None:
    """The other operand can be None, so MySQL keeps the test and moves it into this one too, where
    it computes the value while it plans, as behind an outer JOIN."""
    entry = (
        f"table u1:\n    from rows\n    where n < 100\n    select id, v = {value}\n"
        f"table u2:\n    from rows\n    select id, v = {value.replace('n', 'm')}\n"
        f"table u:\n    {operator} {operands}\n"
        "table g:\n    from u\n    group by v\n    select v, id = min(id)\nquery result:"
    )
    query = f"    from {last}\n    where v is None or v < v\n    select id\n"
    document = time_forms.project(tmp_path, "mysql", query, policy, entry)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert document["sql"].count(written) == 1
    assert other not in document["sql"]


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("zero", ("seconds(0)", "seconds(1)"))
def test_a_relation_stored_for_its_size_can_take_a_guard_with_it(
    tmp_path: Path, policy: str, zero: str
) -> None:
    """A LIMIT takes one guard away and brings another: without both the statement is
    far smaller than the one for whose size it stands."""
    entry = (
        "table t1:\n    from rows\n    let c1 = weeks(id)\n    where c1 >= c1\n"
        "    select id, c2 = (c1 + c1) * id\n"
        "table t2:\n    from t1\n    where c2 == c2 and hours(id) == c2\n"
        "    select c3 = c2, c4 = weeks(id)\n"
        "table t3:\n    from t2\n    where same_value(c4, c3)\n"
        f"    select c3 = c4, c4 = {zero}\n"
        "table t4:\n    union all t2, t3\nquery result:"
    )
    query = (
        "    from t4\n"
        "    where same_value(c4 + seconds(3), microseconds(1) if c3 is not None else c4)\n"
        "    select c7 = c4\n"
    )
    document = time_forms.project(tmp_path, "mysql", query, policy, entry)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert " LIMIT 18446744073709551615)" in document["sql"]


def test_a_quotient_keeps_its_guard_for_the_rows_of_its_table(tmp_path: Path) -> None:
    """MySQL would divide for a row that the table leaves out, before its condition."""
    text = time_forms.file_text(
        "mysql",
        "    from kept\n    where w > hours(1)\n    select k\n",
        "table kept:\n    from rows\n    where n != 0\n"
        "    select k = m, w = (tn - ts) / n\nquery result:",
    )
    emitted = emit_sql(tmp_path, text, "mysql", "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    one_line = " ".join(emitted.json["artifacts"][-1]["sql"].split())
    assert "CASE WHEN (`n` <> 0) THEN CAST(ROUND((CAST((0 - " in one_line


def test_an_average_is_one_exact_quotient(tmp_path: Path) -> None:
    query = "    from rows\n    group by m\n    select v = avg(tn - ts)\n"
    sql = " ".join(time_forms.file_sql(tmp_path, "mysql", query).split())
    calls = [f"{call}({DIFFERENCE})" for call in ("SUM", "COUNT")]
    assert f"CAST(ROUND(({calls[0]} + 0.0) / {calls[1]}, 0) AS SIGNED) AS `v`" in sql
