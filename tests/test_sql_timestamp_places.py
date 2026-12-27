"""A `Timestamp` column of fewer than six decimal places of the seconds in project SQL: PostgreSQL
reads it as any other, and MySQL rounds the other side of a comparison to look an index up."""

from __future__ import annotations

import json
from pathlib import Path
import re
from typing import Any

import pytest

import _pietto_sql_emission as probe

# The decimal places of each Timestamp column; `ts` has them all.
PLACES = {"at": 0, "ct": 0, "bt": 3, "ts": 6}
FIELDS = (
    ("id", "Int", False),
    *((name, "Timestamp", True) for name in PLACES),
    ("day", "Date", True),
)
PROTOCOLS = {"postgres": "postgres_extended", "mysql": "mysql_prepared"}
SIX = " AS DATETIME(6))"


def _sql(
    directory: Path,
    query: str,
    target: str = "mysql",
    places: dict[str, int] = PLACES,
    *,
    entry: str = "query result:",
    policy: str = "preserve_literals",
) -> str:
    """The verified SQL of a query, each literal as the text that it spells."""
    kind = "pg_timestamp" if target == "postgres" else "my_datetime"
    premise = {"key": "parameter_protocol", "scope": "statement"}
    _, data = probe.temporal_case(
        directory,
        target,
        query,
        policy,
        fields=FIELDS,
        entry=entry,
        environment=[premise | {"value": PROTOCOLS[target]}],
        representations={
            name: {
                "storage": {"kind": kind, "fractional_seconds": count},
                "nullable": True,
                "domain": {"kind": "timestamp"},
            }
            for name, count in places.items()
        },
    )
    document: dict[str, Any] = json.loads(data)
    assert document["status"] == "VERIFIED", document.get("blockers")
    return re.sub(
        r"X'([0-9a-f]+)'",
        lambda text: f"'{bytes.fromhex(text[1]).decode()}'",
        document["sql"],
    )


def _written(test: str) -> str:
    """A test as this file writes it: `{x}` is the text or the `?` x as a DATETIME(6), `[c]` is a
    column under that cast."""
    test = re.sub(r"\{(\?|[^}]*)\}", lambda m: f"CAST({_text(m[1])}{SIX}", test)
    test = re.sub(r"\[(\w+)\]", rf"CAST(`\1`{SIX}", test)
    return re.sub(r"(?<![`'\w])(at|bt|ct|ts|day)(?![`'\w])", r"`\1`", test)


def _text(value: str) -> str:
    return value if value == "?" else f"'{value}'"


def _condition(sql: str, opened: str) -> str:
    """What follows `opened`, without the names of the relations."""
    found = sql.partition(opened)[2]
    found = re.split(r"\) SELECT|`p1`", found)[0]
    return re.sub(r"`\w+`\.(?=`)", "", found)


HALF = "2024-01-01 00:00:00.5"
DAY = "2024-01-01 00:00:00"
TESTS = {
    # MySQL rounds the bounds of a range for the index and tests its rows again.
    f'at >= "{HALF}"': f"(at >= {{{HALF}}})",
    f'"{HALF}" > bt': f"({{{HALF}}} > bt)",
    "at < ts": "(at < ts)",
    f'at in ("{HALF}", "{DAY}")': f"(at IN ({{{HALF}}}, {{{DAY}}}))",
    # It takes one option and two equal bounds for an equality, and drops that.
    f'at == "{HALF}"': f"(at IN ({{{HALF}}}, NULL))",
    f'at in ("{HALF}",)': f"(at IN ({{{HALF}}}, NULL))",
    f'not (at != "{HALF}")': f"(NOT (at NOT IN ({{{HALF}}}, NULL)))",
    f'"{HALF}" <= at <= "{HALF}"': f"(at >= {{{HALF}}} AND at <= {{{HALF}}})",
    # The column holds the other side: nothing is rounded.
    f'bt == "{HALF}"': f"(bt = {{{HALF}}})",
    f'"{DAY}" <= at <= "{DAY}"': f"(at BETWEEN {{{DAY}}} AND {{{DAY}}})",
    "at == ct": "(at = ct)",
    "at == day": "(at = [day])",
    "at is None": "(at IS NULL)",
    "not (bt is not None)": "(NOT (bt IS NOT NULL))",
    # Of two columns the test stands again without what is rounded.
    "at == ts": "(at = ts AND [at] = ts)",
    "ts == bt": "(ts = bt AND ts = [bt])",
    "at == bt": "(at = bt AND [at] = bt)",
    # No index answers these.
    f'at != "{HALF}"': f"([at] <> {{{HALF}}})",
    "not (at == ts)": "(NOT ([at] = ts))",
}


@pytest.mark.parametrize("test", TESTS)
def test_mysql_never_answers_a_test_by_a_rounded_time(
    tmp_path: Path, test: str
) -> None:
    sql = _sql(tmp_path / "p", f"    from rows\n    where {test}\n    select id\n")
    assert _condition(sql, "WHERE ") == _written(TESTS[test])


BOUND = {
    "p <= at < q": "((? <= at) AND (at < ?))",
    "at == p": "(at IN (?, NULL))",
    "p == bt": "(bt IN (?, NULL))",
    "p <= at <= q": "(at >= ? AND at <= ?)",
    "at != p": "([at] <> ?)",
}


@pytest.mark.parametrize("test", BOUND)
def test_a_bound_time_stands_once_and_an_index_serves_it(
    tmp_path: Path, test: str
) -> None:
    header = ", ".join(
        f"{name}: Timestamp" for name in ("p", "q") if re.search(rf"\b{name}\b", test)
    )
    entry = f"query result({header}):"
    query = f"    from rows\n    where {test}\n    select id\n"
    sql = _sql(tmp_path / "p", query, entry=entry)
    expected = _written(BOUND[test].replace("?", "{?}"))
    # MySQL text has a blank before some `?`.
    assert _condition(sql, "WHERE ").replace("( ?", "(?") == expected


def test_a_literal_that_is_bound_is_no_known_time(tmp_path: Path) -> None:
    query = f'    from rows\n    where at == "{DAY}"\n    select id\n'
    sql = _sql(tmp_path / "p", query, policy="bind_safe_literals")
    assert " IN (CAST(" in sql and ", NULL)" in sql


@pytest.mark.parametrize("computed", ("now()", "now() - days(7)"))
def test_a_time_of_the_statement_is_a_bound_too(tmp_path: Path, computed: str) -> None:
    query = f"    from rows\n    where at >= {computed}\n    select id\n"
    condition = _condition(_sql(tmp_path / "p", query), "WHERE ")
    assert condition.startswith("(`at` >= ")


@pytest.mark.parametrize(
    ("on", "written"),
    [
        ("rows.at == o.ct", "(at = ct)"),
        ("rows.at == o.ts", "(at = ts AND [at] = ts)"),
        ("rows.ts == o.bt", "(ts = bt AND ts = [bt])"),
        ("rows.at == o.ts and rows.id == o.id", "(at = ts AND [at] = ts)"),
    ],
)
@pytest.mark.parametrize("kind", ("inner", "left"))
def test_a_join_finds_its_rows_by_the_column_itself(
    tmp_path: Path, kind: str, on: str, written: str
) -> None:
    query = (
        f"    from rows\n    let o = rows\n    {kind} join o on {on}\n"
        "    select id = rows.id, other = o.id\n"
    )
    assert _written(written) in _condition(_sql(tmp_path / "p", query), " ON ")


OUTPUTS = {
    # Each relation hands the column on, and the statement's own SELECT casts it.
    "order by": (
        f'    where at >= "{HALF}"\n    select id, bt\n'
        "    order by at desc, id desc\n    limit 5\n",
        ["`s0`.`at` AS `c1`", "`t1`.`c1` AS `c2`", "ORDER BY `t0`.`c2` DESC"],
        ["bt"],
    ),
    "group by": (
        "    group by at\n    select at, n = count()\n",
        ["GROUP BY `s0`.`at`"],
        ["at"],
    ),
    "min": (
        "    select lo = min(at), hi = max(bt)\n",
        [f"CAST(MIN(`s0`.`at`){SIX}", f"CAST(MAX(`s0`.`bt`){SIX}"],
        [],
    ),
    "count_distinct": (
        "    select n = count_distinct(at), m = count_distinct(bt)\n",
        ["COUNT(DISTINCT `s0`.`at`)", "COUNT(DISTINCT `s0`.`bt`)"],
        [],
    ),
    "computed": (
        "    select id, v = coalesce(at, bt)\n    order by v, id\n",
        [f"COALESCE(CAST(`s0`.`at`{SIX}, CAST(`s0`.`bt`{SIX})"],
        [],
    ),
}


@pytest.mark.parametrize("name", OUTPUTS)
def test_an_index_serves_the_order_the_groups_and_the_ends_of_a_column(
    tmp_path: Path, name: str
) -> None:
    query, served, shown = OUTPUTS[name]
    sql = _sql(tmp_path / "p", f"    from rows\n{query}")
    for part in served:
        assert part in sql, sql
    last = sql.rpartition(") SELECT ")[2]
    casts = re.findall(rf"CAST\(`t\d+`\.`c\d+`{re.escape(SIX)} AS `(\w+)`", last)
    assert casts == shown


DISTINCT = {
    "at\n    order by at": ("c0", "{0} IS NULL, {0} ASC", ["at"]),
    "at\n    order by at desc\n    limit 5": ("c0", "{0} DESC", ["at"]),
    "bt, day, at\n    order by day, at desc, bt nulls first\n    limit 5": (
        "c0 c1 c2",
        "{1} IS NULL, {1} ASC, {2} DESC, {0} ASC",
        ["bt", "at"],
    ),
}


@pytest.mark.parametrize("query", DISTINCT)
def test_the_order_of_distinct_times_reads_what_the_distinct_writes(
    tmp_path: Path, query: str
) -> None:
    # MySQL refuses an ORDER BY of a column that its DISTINCT shows under a cast (error 3065).
    names, order, shown = DISTINCT[query]
    sql = _sql(tmp_path / "p", f"    from rows\n    select distinct {query}\n")
    outer, _, rest = sql.rpartition(") SELECT ")[2].partition(" FROM (SELECT DISTINCT ")
    inner, _, after = rest.partition(") AS `__pietto_order` ORDER BY ")
    written, _, sorts = inner.partition(" ORDER BY ")
    columns = [f"`t0`.`{name}`" for name in names.split()]
    assert written.partition(" FROM ")[0] == ", ".join(
        f"{column} AS `c{at}`" for at, column in enumerate(columns)
    )
    assert sorts.partition(" LIMIT ")[0] == order.format(*columns)
    sorted_columns = [column.replace("t0", "__pietto_order") for column in columns]
    assert after == order.format(*sorted_columns)
    cast = rf"CAST\(`__pietto_order`\.`c\d`{re.escape(SIX)} AS `(\w+)`"
    assert re.findall(cast, outer) == shown


@pytest.mark.parametrize(
    ("query", "inner", "shown"),
    (
        ("at", "`t0`.`c0` AS `c0`", ["at"]),
        ("day, bt", "`t0`.`c0` AS `c0`, `t0`.`c1` AS `c1`", ["bt"]),
        ("at, id", None, []),
    ),
)
def test_an_index_finds_the_distinct_times(
    tmp_path: Path, query: str, inner: str | None, shown: list[str]
) -> None:
    # MySQL skips from one value of an index to the next for the column itself alone. Rows with a
    # key are all distinct.
    sql = _sql(tmp_path / "p", f"    from rows\n    select distinct {query}\n")
    if inner is None:
        assert " DISTINCT CAST(`t0`.`c0`" in sql, sql
        return
    assert f" FROM (SELECT DISTINCT {inner} FROM " in sql and sql.count(SIX) == 1
    cast = rf"CAST\(`__pietto_order`\.`c\d`{re.escape(SIX)} AS `(\w+)`"
    assert re.findall(cast, sql) == shown


@pytest.mark.parametrize("time", (HALF, DAY))
def test_no_rounded_time_finds_the_last_row(tmp_path: Path, time: str) -> None:
    # MySQL looks a MAX up by the rounded constant and tests no condition on the row.
    query = f'    from rows\n    where at < "{time}"\n    select hi = max(at)\n'
    sql = _sql(tmp_path / "p", query)
    assert ("MAX(COALESCE(`" in sql) == (time == HALF), sql


def test_a_column_goes_through_tables_to_its_test(tmp_path: Path) -> None:
    entry = (
        "table first:\n    from rows\n    select id, made = at\n"
        "table second:\n    from first\n    where id > 0\n    select id, made\n"
        "query result:"
    )
    query = f'    from second\n    where made >= "{HALF}"\n    select id, made\n'
    sql = _sql(tmp_path / "p", query, entry=entry)
    # The output of the statement alone is under the cast.
    assert sql.count(f"{SIX} AS `made`") == 1
    assert sql.count(SIX) == 2


@pytest.mark.parametrize("operation", ("union all", "union distinct"))
def test_a_set_reads_its_operands_under_the_cast(
    tmp_path: Path, operation: str
) -> None:
    # The set column would have the places of its operands, and a later test an index that rounds.
    entry = (
        "table a:\n    from rows\n    select v = at\n"
        "table b:\n    from rows\n    select v = ct\n"
        f"table s:\n    {operation}:\n        from a\n        from b\nquery result:"
    )
    query = f'    from s\n    where v == "{HALF}"\n    select v\n'
    sql = _sql(tmp_path / "p", query, entry=entry)
    assert len(re.findall(rf"CAST\(`o\d+`\.`c0`{re.escape(SIX)}", sql)) == 2


@pytest.mark.parametrize("places", range(7))
def test_the_places_of_a_postgres_column_change_no_sql(
    tmp_path: Path, places: int
) -> None:
    query = (
        f'    from rows\n    where at >= "{HALF}" and at == ts\n'
        "    select id, at, late = ts > bt\n    order by at\n"
    )
    given = dict.fromkeys(PLACES, places)
    full = _sql(tmp_path / "full", query, "postgres", dict.fromkeys(PLACES, 6))
    assert _sql(tmp_path / "p", query, "postgres", given) == full
