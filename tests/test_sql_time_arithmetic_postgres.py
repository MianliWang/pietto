"""`Duration` on PostgreSQL: the SQL of each call and operator in a file and a project,
what it reads, and the type in which a route returns it."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from _pietto_cli_public import emit_sql
import _pietto_sql_durations as durations
import _pietto_sql_emission as probe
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
# What stands for NULL, which no moved Timestamp and no bucket is.
YEAR_ONE = "TIMESTAMP '0001-01-01'"
NOON = "TIMESTAMP '294276-12-31 12:00:00'"
BELOW = "TIMESTAMP '40999-12-31 23:59:59.999999'"
ABOVE = "TIMESTAMP '49999-12-31 23:59:59.5'"


def _kept(value: str, below: str, above: str, failure: str) -> str:
    return (
        f"NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE({value}, 0.5), {above}),"
        f" {below}), {above}), {below}), CAST((SELECT '{failure}') || '' AS numeric)), 0.5)"
    )


def _duration(value: str) -> str:
    bound = "1000000000000000000"
    return f"CAST({_kept(value, f'-{bound}', bound, OVERFLOW)} AS bigint)"


def _moved(sum_of_both: str) -> str:
    return (
        "(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(COALESCE(NULLIF(LEAST(COALESCE("
        f"{sum_of_both}, {YEAR_ONE}), {ABOVE}),"
        f" {YEAR_ONE}), TIMESTAMP 'infinity'), {BELOW}), {BELOW}), {ABOVE}),"
        f" CAST((SELECT '{LATE_TIME}') || '' AS timestamp)), TIMESTAMP 'infinity')"
        " - INTERVAL '14609700 days')"
    )


def _moved_date(days: str) -> str:
    return (
        f"(DATE '1000-01-01' + CAST({_kept(days, '-1', '3287182', LATE)} AS integer))"
    )


def _nearest(dividend: str, divisor: str) -> str:
    return (
        f"round(div((CAST({dividend} AS pg_catalog.numeric) * 10), {divisor}) * 0.1, 0)"
    )


def _guarded(dividend: str, divisor: str) -> str:
    """NaN is a divisor of 0 and the quotient that has one."""
    known = f"COALESCE(CAST({divisor} AS numeric), 0.5)"
    divisor = f"NULLIF(COALESCE(NULLIF({known}, 0), 'NaN'), 0.5)"
    quotient = f"NULLIF(COALESCE({_nearest(dividend, divisor)}, 0.5), 'NaN')"
    failure = f"CAST((SELECT '{ZERO}') || '' AS numeric)"
    return f"CAST(NULLIF(COALESCE({quotient}, {failure}), 0.5) AS bigint)"


# The last time before 1000-01-06.
MONDAY = "TIMESTAMP '1000-01-01' + INTERVAL '431999999999 microseconds'"
YEARS = "INTERVAL '14609700 days'"
HOUR = "(1 * CAST(3600000000 AS bigint))"
DIFFERENCE = 'CAST(EXTRACT(EPOCH FROM "tn" - "ts") * 1000000 AS bigint)'


@pytest.mark.parametrize(
    ("form", "sql"),
    [
        ("tn - ts", DIFFERENCE),
        ("dn - d", '(("dn" - "d") * CAST(86400000000 AS bigint))'),
        ("minutes(30)", "(30 * CAST(60000000 AS bigint))"),
        ("microseconds(n)", _duration('CAST("n" AS numeric) * 1')),
        ("hours(n)", _duration('CAST("n" AS numeric) * 3600000000')),
        # A difference of two Timestamps leaves room for three more.
        ("(tn - ts) + (tn - ts)", f"({DIFFERENCE} + {DIFFERENCE})"),
        ("(tn - ts) * 3", f"({DIFFERENCE} * 3)"),
        ("(tn - ts) * n", _duration(f'CAST({DIFFERENCE} AS numeric) * "n"')),
        (
            "hours(n) + (tn - ts)",
            _duration(
                f"{_duration('CAST("n" AS numeric) * 3600000000')} + {DIFFERENCE}"
            ),
        ),
        ("(tn - ts) / n", _guarded(DIFFERENCE, '"n"')),
        # A literal shows that the divisor is not 0.
        (
            "(tn - ts) / -2",
            f"CAST({_nearest(DIFFERENCE, 'CAST((-2) AS pg_catalog.numeric)')} AS bigint)",
        ),
        ("(tn - ts) / 0", _guarded(DIFFERENCE, "0")),
        (
            "ts + hours(1)",
            _moved(f"\"ts\" + {YEARS} + {HOUR} * INTERVAL '1 microsecond'"),
        ),
        (
            "hours(1) + ts",
            _moved(f"{HOUR} * INTERVAL '1 microsecond' + {YEARS} + \"ts\""),
        ),
        (
            "ts - (tn - ts)",
            _moved(
                f'"ts" + {YEARS} - CAST(CAST({DIFFERENCE} AS text)'
                " || ' microseconds' AS interval)"
            ),
        ),
        (
            "d - weeks(2)",
            _moved_date(
                "\"d\" - DATE '1000-01-01' - (2 * CAST(604800000000 AS bigint)) / 86400000000"
            ),
        ),
        (
            "days(n) + d",
            _moved_date(
                f"{_duration('CAST("n" AS numeric) * 86400000000')} / 86400000000"
                " + (\"d\" - DATE '1000-01-01')"
            ),
        ),
        (
            "total_seconds(tn - ts)",
            f"CAST(CAST({DIFFERENCE} AS numeric) * 0.000001 AS numeric(18, 6))",
        ),
        ("tn - ts > minutes(30)", f"{DIFFERENCE} > (30 * CAST(60000000 AS bigint))"),
        # An hour, a quarter and a day begin with 1000-01-01: no bucket starts before it.
        (
            "date_bin(minutes(15), ts)",
            "date_bin(INTERVAL '900000000 microseconds', \"ts\","
            " TIMESTAMP '2000-01-03 00:00:00')",
        ),
        (
            "date_bin(days(7), ts)",
            "date_bin(INTERVAL '604800000000 microseconds',"
            f' NULLIF(COALESCE(NULLIF(GREATEST(COALESCE("ts", {NOON}),'
            f" {MONDAY}), {MONDAY}), CAST((SELECT '{LATE_TIME}') || '' AS timestamp)),"
            f" {NOON}), TIMESTAMP '2000-01-03 00:00:00')",
        ),
    ],
)
def test_postgres_spells_each_form(tmp_path: Path, form: str, sql: str) -> None:
    emitted = time_forms.file_sql(tmp_path, "postgres", time_forms.body(form))
    one_line = " ".join(emitted.split()).replace("( ", "(").replace(" )", ")")
    assert f'{sql} AS "v"' in one_line


def test_the_width_of_a_bucket_is_no_bound_value(tmp_path: Path) -> None:
    """The SQL holds the width, also of a number that a `let` names, while a factor
    beside a `Duration` is a bound value, whose range the guard must not follow."""
    query = (
        "    from rows\n    let k = 15\n"
        "    select v = date_bin(minutes(k), ts), w = (tn - ts) * 3, k\n"
    )
    document = time_forms.project(
        tmp_path / "project", "postgres", query, "bind_safe_literals"
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    assert [value["value"] for value in document["fixed_values"]] == ["3"]
    assert "date_bin(INTERVAL '900000000 microseconds', " in document["sql"]
    assert (
        " * CAST($1 AS pg_catalog.int8), 0.5), 1000000000000000000)"
        in (document["sql"])
    )


@pytest.mark.parametrize("policy", ("preserve_literals", "bind_safe_literals"))
@pytest.mark.parametrize("form", durations.FORMS_AND_FAILS)
def test_a_project_verifies_each_form_and_states_its_type(
    tmp_path: Path, form: str, policy: str
) -> None:
    document = time_forms.project(
        tmp_path / "project", "postgres", time_forms.body(form), policy
    )
    assert document["status"] == "VERIFIED", document["blockers"]
    representation = document["columns"][1]["representation"]
    value = durations.expected(form, durations.MIDDLE)
    if type(value) is int:
        assert representation["storage"] == {"kind": "pg_int8"}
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
    ),
)
def test_tables_that_each_move_the_value_before_multiply_nothing(
    tmp_path: Path, step: str
) -> None:
    # PostgreSQL merges the tables: a guard that read its value twice would double at each.
    tables = "table s0:\n    from rows\n    select id, n, ts, w = hours(m)\n"
    for last in range(39):
        tables += f"table s{last + 1}:\n    from s{last}\n    select id, n, {step}\n"
    text = time_forms.file_text(
        "postgres", "    from s39\n    select id, ts, w\n", f"{tables}query result:"
    )
    emitted = emit_sql(tmp_path, text, "postgres", "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])


@pytest.mark.parametrize(
    "query",
    (
        "    where tn - ts > minutes(30)\n    select id\n",
        "    let w = tn - ts\n    group by w\n    select w, c = count(), s = sum(n)\n",
        "    group by m\n    select m, s = sum(tn - ts), a = min(tn - ts), b = max(tn - ts)\n",
        "    group by m\n    select m, s = total_seconds(max(ts) - min(ts))\n",
        "    group by m\n    select m, s = sum(tn - ts if n > 0 else None)\n    having sum(dn - d) > days(1)\n",
        "    let w = tn - ts\n    select id, w\n    order by w desc, id\n",
        "    select distinct:\n        w = dn - d\n",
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
    if "select distinct" not in query:  # A project's alone.
        assert time_forms.file_sql(tmp_path, "postgres", query)
    document = time_forms.project(tmp_path / "project", "postgres", query)
    assert document["status"] == "VERIFIED", document["blockers"]


def test_an_average_is_one_exact_quotient(tmp_path: Path) -> None:
    """Of the sum by the count, over a group and over a window; neither can fail."""
    group = "    from rows\n    select v = avg(tn - ts)\n"
    window = "    from rows\n    let w = tn - ts\n    select v = avg(w) window(partition by m)\n"
    over = ' OVER (PARTITION BY "m")'
    for query, frame in ((group, ""), (window, over)):
        sql = " ".join(time_forms.file_sql(tmp_path, "postgres", query).split())
        calls = [f"{call}({DIFFERENCE}){frame}" for call in ("SUM", "COUNT")]
        assert (
            f"CAST(round(div(({calls[0]} * 10), {calls[1]}) * 0.1, 0) AS bigint)" in sql
        )
        assert "Pietto " not in sql


def _over_a_field(directory: Path, kind: str, storage: str, domain: Any) -> Any:
    """The document of `minutes(n)` over one field, or of the field itself."""
    item = "minutes(n)" if kind == "Int" else "n"
    _, data = probe.temporal_case(
        directory / "project",
        "postgres",
        f"    from rows\n    select v = {item}\n",
        fields=(("n", kind, False),),
        representations={
            "n": {"storage": {"kind": storage}, "nullable": False, "domain": domain}
        },
    )
    return json.loads(data)


def test_a_project_guards_only_a_range_that_can_pass(tmp_path: Path) -> None:
    for number, (storage, bits) in enumerate((("pg_int4", 32), ("pg_int8", 64))):
        domain = {
            "kind": "int_range",
            "min": str(-(2 ** (bits - 1))),
            "max": str(2 ** (bits - 1) - 1),
        }
        document = _over_a_field(tmp_path / str(number), "Int", storage, domain)
        assert document["status"] == "VERIFIED"
        evidence = [e for r in document["requirements"] for e in r["evidence"]]
        marked = {"overflow": "target_checked_signed64_narrowing"} in evidence
        guarded = OVERFLOW in document["sql"]
        assert (guarded, marked) == (bits == 64, bits == 64), storage


def test_no_contract_declares_a_duration(tmp_path: Path) -> None:
    domain = {"kind": "int_range", "min": "0", "max": "9"}
    document = _over_a_field(tmp_path, "Duration", "pg_int8", domain)
    assert [
        (blocker["code"], blocker["subject"]["detail"])
        for blocker in document["blockers"]
    ] == [("PIE-B1003", "field_storage_not_admitted")]


def test_a_type_that_the_file_names_duration_is_no_duration(tmp_path: Path) -> None:
    query = "    from rows\n    select v = n + 1\n"
    own = "type Duration = Int\nquery result:"
    text = time_forms.file_text("postgres", query, own).replace(
        "    n: Int\n", "    n: Duration\n"
    )
    emitted = emit_sql(tmp_path, text, "postgres", "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    assert OVERFLOW not in emitted.json["artifacts"][-1]["sql"]
