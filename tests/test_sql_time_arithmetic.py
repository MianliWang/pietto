"""`Duration`, `Instant` and zones in SQL emission: a target that does not write a form yet
refuses it, and writes no SQL that means something else: MySQL subtracts two DATETIME values
as numbers. `test_sql_instants.py` has the SQL of an `Instant`, `test_sql_time_zones.py` that of a
zone."""

from __future__ import annotations

from pathlib import Path

import pytest

from _pietto_cli_public import emit_sql
from _pietto_semantic_time import FIELDS, SOURCE, program
import _pietto_sql_time as time_forms

ZONES = 'local(instant(a, "UTC"), "Europe/Paris")'


@pytest.mark.parametrize(
    ("target", "item"),
    # No column holds a Duration.
    [(t, item) for t in ("postgres", "mysql", "sqlite") for item in ("f", "min(f)")]
    # A SQLite file has no Instant yet, and no Decimal.
    + [("sqlite", item) for item in (ZONES, "i", "count(i)", "total_seconds(b - a)")],
)
def test_a_file_refuses_each_form(tmp_path: Path, target: str, item: str) -> None:
    emitted = emit_sql(tmp_path, program(item, target), target, "--format", "json")
    assert emitted.code == 1
    assert [d["code"] for d in emitted.json["diagnostics"]] == ["PIE-B1000"]
    assert emitted.json["artifacts"] == []


@pytest.mark.parametrize(
    ("target", "item"),
    [("postgres", "min(f)"), ("mysql", "f"), ("sqlite", ZONES)],
)
def test_a_reader_of_a_refused_table_is_refused(
    tmp_path: Path, target: str, item: str
) -> None:
    # The reader's own fields are Ints; its SQL would hold what the target refuses.
    source = (
        program(item, target).replace("query result:", "table spans:")
        + "query ids:\n    from spans\n    select n = count()\n"
    )
    emitted = emit_sql(tmp_path, source, target, "--format", "json")
    assert [d["code"] for d in emitted.json["diagnostics"]] == ["PIE-B1000"] * 2
    assert emitted.json["artifacts"] == []


CHECK = "check rule:\n    from trips\n"


# Rules that hold a stored Duration in each clause, those of a computed one, which each target
# writes, and those of an Instant, which a SQLite file refuses.
RULES = (
    # A rule of the shape or of a type, then checks that hold one in each clause.
    ("    late = check(b - a <= f)\n", ""),
    ("    gap: Gap\n", "type Gap = Duration:\n    ensure self > seconds(0)\n"),
    ("", f"{CHECK}    let gap = b - a\n    ensure gap > f\n"),
    ("", f"{CHECK}    where b - a > f\n    ensure n > 0\n"),
    ("", f"{CHECK}    select f\n    ensure f is not None\n"),
    ("", f"{CHECK}    group by f\n    ensure count() < 2\n"),
    ("", f"{CHECK}    group by n\n    ensure max(b) - min(a) == max(f)\n"),
    (
        "",
        "table long:\n    from trips\n    select id, f\n"
        "check rule:\n    from long\n    ensure id > 0\n",
    ),
    (
        "",
        "table longest:\n    from trips\n    where b - a > f\n    select id\n"
        "check rule:\n    from longest\n    ensure id > 0\n",
    ),
)
COMPUTED = (
    ("    late = check(d + days(n) > d)\n", ""),
    ("    late = check(b - a <= hours(n))\n", ""),
    ("", f"{CHECK}    ensure b - a == a - b\n"),
    ("", f"{CHECK}    where b - a > hours(1)\n    ensure n > 0\n"),
    ("", f"{CHECK}    select id, gap = b - a\n    ensure id > 0\n"),
    ("", f"{CHECK}    group by n\n    ensure max(b) - min(a) == hours(1)\n"),
    ("", f"{CHECK}    ensure (b - a) / 2 > hours(1)\n"),
    ("", f"{CHECK}    ensure (b - a) / n > hours(1)\n"),
    ("", f"{CHECK}    group by n\n    ensure sum(b - a) / count(b - a) < hours(30)\n"),
    (
        "",
        "table gaps:\n    from trips\n    select id, gap = b - a\n"
        "check rule:\n    from gaps\n    ensure id > 0\n",
    ),
)
INSTANTS = (
    ('    late = check(instant(a, "UTC") <= i)\n', ""),
    ('    late = check(local(i, "UTC") <= b)\n', ""),
    ("", f"{CHECK}    ensure i <= j\n"),
    ("", f"{CHECK}    ensure j is not None\n"),
    ("", f"{CHECK}    ensure count(j) > 1\n"),
    (
        "",
        f"{CHECK}    ensure any(o.i == trips.i and o.id != trips.id for o in trips)\n",
    ),
)


@pytest.mark.parametrize(
    ("target", "item", "rule"),
    [(target, *case) for target in ("postgres", "mysql", "sqlite") for case in RULES]
    + [("sqlite", *case) for case in INSTANTS],
)
def test_a_data_rule_refuses_each_form(
    tmp_path: Path, target: str, item: str, rule: str
) -> None:
    source = f"{FIELDS}{item}{SOURCE.format(target)}{rule}"
    emitted = emit_sql(tmp_path, source, target, "--kind", "check", "--format", "json")
    # The other rules of the shape have their SQL.
    (refusal,) = emitted.json["diagnostics"]
    assert (emitted.code, refusal["code"]) == (1, "PIE-B1000")
    name, reason = refusal["message"].partition(" rule ")[2].split(". ")
    stored = "a stored column holds no Duration; declare an Int and read it as microseconds(n)"
    unwritten = "SQL has no Instant value yet"
    assert reason == (unwritten if (item, rule) in INSTANTS else stored)
    emitted_names = {artifact["name"] for artifact in emitted.json["artifacts"]}
    assert "trips.id.not_null" in emitted_names and name not in emitted_names


@pytest.mark.parametrize("target", ("postgres", "mysql", "sqlite"))
@pytest.mark.parametrize(("item", "rule"), COMPUTED)
def test_a_data_rule_computes_a_duration(
    tmp_path: Path, item: str, rule: str, target: str
) -> None:
    source = f"{FIELDS}{item}{SOURCE.format(target)}{rule}"
    emitted = emit_sql(tmp_path, source, target, "--kind", "check", "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    rules = {rule["name"]: rule["sql"] for rule in emitted.json["checks"]}
    sql = rules["rule" if rule else "trips.late"]
    difference = {
        "postgres": " * 1000000 AS bigint)",
        "mysql": "(0 - TIMESTAMPDIFF(MICROSECOND, ",
        "sqlite": ") * 1000000 - CAST(SUBSTR(",
    }[target]
    assert difference in sql or "86400000000" in sql


@pytest.mark.parametrize("target", ("postgres", "mysql", "sqlite"))
def test_a_data_rule_averages_durations_where_files_do(
    tmp_path: Path, target: str
) -> None:
    rule = f"{CHECK}    group by n\n    ensure avg(b - a) < hours(30)\n"
    source = f"{FIELDS}{SOURCE.format(target)}{rule}"
    emitted = emit_sql(tmp_path, source, target, "--kind", "check", "--format", "json")
    if target == "sqlite":
        (refusal,) = emitted.json["diagnostics"]
        assert (emitted.code, refusal["code"]) == (1, "PIE-B1000")
        assert (
            "no avg of a Duration yet; write sum(d) / count(d) if count(d) > 0 else None"
            in str(refusal)
        )
        return
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    rules = {rule["name"]: rule["sql"] for rule in emitted.json["checks"]}
    mean = {"postgres": "CAST(round(div((SUM(", "mysql": "CAST(ROUND((SUM("}[target]
    assert mean in rules["rule"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(("item", "rule"), INSTANTS)
def test_a_data_rule_reads_an_instant(
    tmp_path: Path, item: str, rule: str, target: str
) -> None:
    source = f"{FIELDS}{item}{SOURCE.format(target)}{rule}"
    emitted = emit_sql(tmp_path, source, target, "--kind", "check", "--format", "json")
    assert (emitted.code, emitted.json["diagnostics"]) == (0, [])
    rules = {rule["name"]: rule["sql"] for rule in emitted.json["checks"]}
    # MySQL holds an Instant as the time in UTC that it is.
    converts = target == "postgres" and "UTC" in item
    assert (
        " AT TIME ZONE 'UTC')" in rules["rule" if rule else "trips.late"]
    ) == converts


@pytest.mark.parametrize("target", ("postgres", "mysql", "sqlite"))
def test_a_data_rule_shows_the_stored_times_that_it_does_not_read(
    tmp_path: Path, target: str
) -> None:
    source = f"{FIELDS}    few = check(n > 0)\n{SOURCE.format(target)}"
    emitted = emit_sql(tmp_path, source, target, "--kind", "check", "--format", "json")
    assert emitted.code == 0
    rules = {rule["name"]: rule for rule in emitted.json["checks"]}
    quote = '"' if target == "postgres" else "`"
    assert f"AS {quote}f{quote}" in rules["trips.few"]["rows_sql"]
    # On MySQL `IS NULL` is true for the date 0000-00-00 of a column that is NOT NULL.
    absent = "<=> NULL" if target == "mysql" else "IS NULL"
    for field, test in (("a", absent), ("i", absent), ("f", "IS NULL")):
        assert rules[f"trips.{field}.not_null"]["sql"].endswith(f"{quote} {test}")


# A decimal count, and the call of an `Int` that it is. The width of a bucket stands in the SQL.
COUNTS = (
    ("seconds(1.5)", "microseconds(1500000)"),
    ("ts + hours(-0.5)", "ts + microseconds(-1800000000)"),
    ("minutes(7.25 + 0.25)", "microseconds(450000000)"),
    ("milliseconds(0.001)", "microseconds(1)"),
    ("weeks(0.5)", "microseconds(302400000000)"),
    ("d + days(2.0)", "d + days(2)"),
    ("date_bin(minutes(7.5), ts)", "date_bin(microseconds(450000000), ts)"),
    ("hours(HALF)", "microseconds(1800000000)"),
    ("hours(-HALF)", "microseconds(-1800000000)"),
    ("hours(DAY)", "hours(24)"),
)
CONSTANTS = "HALF: Decimal(3, 2) = 0.5\n\nDAY: Decimal(3, 1) = 24\n\nquery result:"


@pytest.mark.parametrize("target", ("postgres", "mysql", "duckdb", "sqlite"))
def test_a_decimal_count_has_the_sql_of_its_int(tmp_path: Path, target: str) -> None:
    decimal, whole = (
        time_forms.project(
            tmp_path / str(side),
            target,
            "    from rows\n    select:\n"
            + "".join(
                f"        v{at} = {forms[side]}\n" for at, forms in enumerate(COUNTS)
            ),
            entry=CONSTANTS,
        )
        for side in (0, 1)
    )
    assert (decimal["status"], whole["status"]) == ("VERIFIED", "VERIFIED")
    assert decimal["sql"] == whole["sql"]
    assert decimal["columns"] == whole["columns"]


def test_a_decimal_count_stays_in_the_sql_of_bound_literals(tmp_path: Path) -> None:
    """Its number is no value that the query writes, so no other can take its place."""
    document = time_forms.project(
        tmp_path / "project",
        "postgres",
        "    from rows\n    let wait = 1.5\n"
        "    where tn - ts > seconds(wait) and n > 7\n    select id\n",
        "bind_safe_literals",
    )
    assert document["status"] == "VERIFIED"
    assert "CAST(1500000 AS" in document["sql"]
    assert len(document["fixed_values"]) == 1


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_file_has_the_sql_of_the_int_for_a_decimal_count(
    tmp_path: Path, target: str
) -> None:
    for forms in COUNTS:
        texts = [
            time_forms.file_text(
                target, f"    from rows\n    select v = {form}\n", CONSTANTS
            )
            for form in forms
        ]
        decimal, whole = (
            emit_sql(tmp_path, text, target, "--format", "json") for text in texts
        )
        assert (decimal.code, whole.code) == (0, 0), forms
        assert decimal.json["artifacts"] == whole.json["artifacts"]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_an_unread_window_stays_where_a_later_test_can_fail(
    tmp_path: Path, target: str
) -> None:
    """Without it a server may compute the test for a row that the table leaves out."""
    table = (
        "table few:\n    from rows\n    where n < 10\n"
        "    select id, n, d, ts, w = tn - ts, r = row_number() window(order by id)\n"
        "query result:"
    )
    tests = {
        "hours(n) > hours(1)": True,
        "w * 2 > hours(1)": True,
        "w * n > hours(1)": True,
        "w + hours(n) > w": True,
        "w / n > hours(1)": True,
        "w / 2 > hours(1)": False,
        "ts + hours(1) > ts": True,
        "d + days(n) > d": True,
        "date_bin(days(7), ts) < ts": True,
        "add_months(ts, 1) > ts": True,
        "minutes(3) > minutes(1)": False,
        "w > hours(1)": False,
        "-w > hours(1)": False,
        "total_seconds(w) > 5": False,
    }
    kept = {}
    for number, test in enumerate(tests):
        query = f"    from few\n    where {test}\n    select id\n"
        document = time_forms.project(
            tmp_path / str(number), target, query, entry=table
        )
        kept[test] = "ROW_NUMBER" in document["sql"].upper()
    assert kept == tests
