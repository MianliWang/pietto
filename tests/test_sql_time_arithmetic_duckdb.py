"""`Duration` on DuckDB: the SQL of each call and operator in a project and the type that the
document states. `tests/test_execution_api_duckdb_arrow.py` runs them."""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

import _pietto_sql_duckdb as duckdb
import _pietto_sql_durations as durations
import _pietto_sql_time as time_forms
from pietto.compiler import compile_sql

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
MOST = 999_999_999_999_999_999


def _checked(tested: str, low: int, high: int, failure: str, kept: str) -> str:
    return (
        f"CASE WHEN {tested} NOT BETWEEN {low} AND {high}"
        f" THEN error('{failure}') ELSE {kept} END"
    )


def _duration(tested: str, kept: str) -> str:
    return _checked(tested, -MOST, MOST, OVERFLOW, kept)


def _moved(tested: str, moved: str | None = None) -> str:
    kept = f"make_timestamp({moved or tested})"
    return _checked(tested, -30610224000000000, 253402300799499999, LATE_TIME, kept)


def _nearest(dividend: str, divisor: str, kind: str = "BIGINT") -> str:
    """The halves of the quotient, and from them the whole number."""
    halves = (
        f"((CAST({dividend} AS {kind}) * CAST(2 AS {kind}))"
        f" // CAST({divisor} AS {kind}))"
    )
    return f"{halves} // 2 + {halves} % 2"


# The columns of FIELDS.
TS, D, N, TN, DN, M = (f'"c{i}"' for i in range(1, 7))
BETWEEN = f"(epoch_us({TN}) - epoch_us({TS}))"
HOUR = "(CAST(1 AS BIGINT) * 3600000000)"
HOURS = _checked(N, -277777777, 277777777, OVERFLOW, f"{N} % 277777778 * 3600000000")
MONDAY = "CAST('2000-01-03 00:00:00.000000' AS TIMESTAMP)"


@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("tn - ts", BETWEEN),
        ("dn - d", f"(({DN} - {D}) * 86400000000)"),
        ("hours(1)", HOUR),
        ("hours(n)", HOURS),
        # A difference of two Timestamps leaves room for three more.
        ("(tn - ts) + (tn - ts)", f"({BETWEEN} + {BETWEEN})"),
        ("(tn - ts) * 3", f"({BETWEEN} * CAST(3 AS BIGINT))"),
        ("-(tn - ts)", f"-({BETWEEN})"),
        ("abs(tn - ts)", f"abs({BETWEEN})"),
        (
            "n * (tn - ts)",
            _duration(
                f"CAST({BETWEEN} AS HUGEINT) * {N}",
                f"CAST(CAST({BETWEEN} AS HUGEINT) * {N} AS BIGINT)",
            ),
        ),
        # The second read of a value leaves its guard to the first and cannot overflow. DuckDB
        # knows no range of an `xor`, so it never takes away the test that holds the first.
        (
            "hours(n) - (tn - ts)",
            _duration(
                f"xor({HOURS} - {BETWEEN}, 0)",
                f"({N} % 277777778 * 3600000000) - {BETWEEN}",
            ),
        ),
        ("ts + hours(1)", _moved(f"epoch_us({TS}) + {HOUR}")),
        ("hours(1) + ts", _moved(f"epoch_us({TS}) + {HOUR}")),
        (
            "ts - hours(n)",
            _moved(
                f"xor(epoch_us({TS}) - {HOURS}, 0)",
                f"epoch_us({TS}) - ({N} % 277777778 * 3600000000)",
            ),
        ),
        (
            "d - weeks(2)",
            _checked(
                f"{D} - DATE '1000-01-01' - (CAST(2 AS BIGINT) * 604800000000) // 86400000000",
                0,
                3287181,
                LATE,
                f"{D} - CAST((CAST(2 AS BIGINT) * 604800000000) // 86400000000 AS INTEGER)",
            ),
        ),
        (
            "total_seconds(tn - ts)",
            f"CAST(CAST({BETWEEN} AS DECIMAL(18,0)) * CAST('0.000001' AS DECIMAL(7,6))"
            " AS DECIMAL(18,6))",
        ),
        # An hour, a quarter and a day begin with 1000-01-01: no bucket starts before it.
        (
            "date_bin(minutes(15), ts)",
            f"time_bucket(to_microseconds(900000000), {TS}, {MONDAY})",
        ),
        (
            "date_bin(days(7), ts)",
            _checked(
                f"epoch_us({TS})",
                -30609792000000000,
                2**63 - 1,
                LATE_TIME,
                f"time_bucket(to_microseconds(604800000000), {TS}, {MONDAY})",
            ),
        ),
        ("(tn - ts) / 2", f"({_nearest(BETWEEN, 'CAST(2 AS BIGINT)')})"),
        (
            "(tn - ts) / n",
            f"coalesce(({_nearest(BETWEEN, f'nullif({N}, 0)')}),"
            f" CASE WHEN {BETWEEN} IS NOT NULL AND {N} = 0 THEN error('{ZERO}') END)",
        ),
        ("ts - None", f"(epoch_us({TS}) - epoch_us(CAST(NULL AS TIMESTAMP)))"),
        ("None - ts", f"(epoch_us(CAST(NULL AS TIMESTAMP)) - epoch_us({TS}))"),
    ],
)
def test_duckdb_spells_each_form(tmp_path: Path, form: str, sql: str) -> None:
    document = time_forms.project(tmp_path / "p", "duckdb", time_forms.body(form))
    assert document["status"] == "VERIFIED", document["blockers"]
    assert f'{sql} AS "v"' in document["sql"]


def test_a_let_that_names_the_width_or_the_origin_of_a_bucket_is_no_column(
    tmp_path: Path,
) -> None:
    query = (
        "    from rows\n    let w = minutes(15) + hours(1)\n"
        '    let o = "2024-01-01 00:10:00"\n    select id, v = date_bin(w, ts, o)\n'
    )
    document = time_forms.project(tmp_path / "p", "duckdb", query)
    sql = str(document["sql"])
    assert sql.count("2024-01-01 00:10:00") == sql.count("4500000000") == 1
    # The units of the width stand in no table of the SQL.
    assert " * 60000000" not in sql and " * 3600000000" not in sql


@pytest.mark.parametrize("form", durations.FORMS_AND_FAILS)
def test_a_document_states_the_type_of_each_form(tmp_path: Path, form: str) -> None:
    document = time_forms.project(tmp_path / "p", "duckdb", time_forms.body(form))
    assert document["status"] == "VERIFIED", document["blockers"]
    representation = document["columns"][1]["representation"]
    value = durations.expected(form, durations.MIDDLE)
    if type(value) is int:
        assert document["columns"][1]["logical_type"]["name"] == "Duration"
        assert representation["storage"] == {"kind": "arrow_int64"}
        assert representation["domain"] == durations.DURATION
    else:
        assert representation["domain"]["kind"] in {
            "date",
            "timestamp",
            "bool01",
            "decimal",
        }


@pytest.mark.parametrize(
    "step", ("{} + hours(n)", "hours(m) + ({})", "{} - (tn - ts)", "add_months({}, n)")
)
def test_no_guard_of_a_nested_form_is_repeated(tmp_path: Path, step: str) -> None:
    form = "ts"
    for depth in range(1, 9):
        form = step.format(form)
        document = time_forms.project(
            tmp_path / str(depth), "duckdb", time_forms.body(form)
        )
        assert str(document["sql"]).count(LATE_TIME) == depth


# DuckDB computes a stage before a condition over it that can fail itself, as any that calculates.
@pytest.mark.parametrize(
    ("lets", "condition", "stage"),
    [
        ("v = hours(n)", "m + 1 < 50", "p0"),
        ("v = m * n", "tn - ts > hours(1)", "p0"),
        ("v = hours(n); w = tn - ts", "w > hours(1)", "p0"),
        ("w = tn - ts; v = hours(n)", "w > hours(1)", "p1"),
        # The condition reads the value that can fail, or none can.
        ("v = hours(n)", "v > hours(1)", "p1"),
        ("v = hours(n); w = v - hours(1)", "abs(w) > hours(1)", "p2"),
        ("v = tn - ts", "m + 1 < 50", "p1"),
    ],
)
def test_a_where_stands_in_the_first_stage_that_can_fail_without_it(
    tmp_path: Path, lets: str, condition: str, stage: str
) -> None:
    body = "".join(f"    let {text}\n" for text in lets.split("; "))
    query = f"    from rows\n{body}    where {condition}\n    select id, v\n"
    document = time_forms.project(tmp_path / "p", "duckdb", query)
    assert document["status"] == "VERIFIED", document["blockers"]
    stages = re.split(r'(?:WITH |, )"(\w+)" AS (?:MATERIALIZED )?\(', document["sql"])
    held = dict(zip(stages[1::2], stages[2::2], strict=True))
    assert [name for name, sql in held.items() if " WHERE " in sql] == [stage]


# `w` is computed in a stage before that of `v`, and each stage up to its own carries it on.
@pytest.mark.parametrize("order", ("v w", "v x w", "v w x"))
@pytest.mark.parametrize(
    ("value", "test"),
    (
        ("tn - ts", "w > hours(1)"),
        ("any(o.n == rows.n and o.m > rows.m for o in rows)", "(w or m + 1 < 3)"),
        ("Float(m) * 0.5", "w + 1.0 < 3.0"),
    ),
)
def test_a_let_that_an_early_where_reads_is_computed_once(
    tmp_path: Path, order: str, value: str, test: str
) -> None:
    lets = {"v": "m * n", "x": "hours(m)", "w": value}
    body = "".join(f"    let {name} = {lets[name]}\n" for name in order.split())
    documents = [
        time_forms.project(
            tmp_path / str(number),
            "duckdb",
            f"    from rows\n{body}{where}    select id, {', '.join(order.split())}\n",
        )
        for number, where in enumerate(("", f"    where {test}\n"))
    ]
    assert {document["status"] for document in documents} == {"VERIFIED"}
    # No stage selects a column that nothing reads.
    assert duckdb.fenced_ctes(documents[1])
    plain, early = (str(document["sql"]) for document in documents)
    mark = {"t": "epoch_us(", "a": "EXISTS", "F": "'0.5'"}[value[0]]
    assert '"w' in early and early.count(mark) == plain.count(mark) > 0


def test_a_divisor_that_is_zero_fails_once_in_a_nested_quotient(tmp_path: Path) -> None:
    form = "(tn - ts)"
    for depth in range(1, 5):
        form = f"({form} / m)"
        document = time_forms.project(
            tmp_path / str(depth), "duckdb", time_forms.body(form)
        )
        assert str(document["sql"]).count(ZERO) == depth


def test_an_average_is_one_exact_quotient(tmp_path: Path) -> None:
    query = "    from rows\n    group by m\n    select v = avg(tn - ts)\n"
    document = time_forms.project(tmp_path / "p", "duckdb", query)
    sql = str(document["sql"])
    mean = _nearest('sum("a0")', 'count("a0")', "HUGEINT")
    assert f"CAST({mean} AS BIGINT)" in sql
    # Each value is computed once.
    assert sql.count(f"{BETWEEN} AS ") == sql.count(BETWEEN) == 1


def test_no_source_column_holds_a_duration(tmp_path: Path) -> None:
    fields = (("id", "Int", False), ("w", "Duration", False))
    entry = duckdb.source_entry("rows", (("id", "Int", False), ("w", "Int", False)))
    shape = "shape Row:\n" + "".join(f"    {n}: {k}\n" for n, k, _ in fields)
    emission = compile_sql(
        duckdb.write(
            tmp_path / "p",
            "query result:\n    from rows\n    select id, w\n",
            duckdb.contract(entry),
            f'{shape}source rows: Row = duckdb.arrow("rows")\n',
        ),
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    assert emission.status == "BLOCKED"


def test_a_type_that_a_module_names_duration_keeps_its_own_arithmetic(
    tmp_path: Path,
) -> None:
    fields = "    id: Int\n    ts: Timestamp\n    tn: Timestamp\n    n: Duration\n"
    entry = duckdb.source_entry(
        "rows",
        tuple(
            (name, kind, False)
            for name, kind in (
                ("id", "Int"),
                ("ts", "Timestamp"),
                ("tn", "Timestamp"),
                ("n", "Int"),
            )
        ),
    )
    emission = compile_sql(
        duckdb.write(
            tmp_path / "p",
            "query result:\n    from rows\n    select id, a = -n, w = tn - ts\n",
            duckdb.contract(entry),
            f"type Duration = Int\n\nshape Row:\n{fields}\n"
            'source rows: Row = duckdb.arrow("rows")\n',
        ),
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    document = json.loads(emission.document)
    assert document["status"] == "VERIFIED", document["blockers"]
    kinds = [c["representation"]["domain"]["kind"] for c in document["columns"]]
    assert kinds == ["int_range", "int_range", "duration"]
