"""`local` and `instant` in a named zone in SQL: what each target emits in a file and a project,
and what SQLite, which knows no zone, refuses."""

from __future__ import annotations

from pathlib import Path
import re
from typing import Any

import pytest

from _pietto_cli_public import emit_sql
import _pietto_sql_instants as instants
import _pietto_sql_zones as zones

POLICIES = ("preserve_literals", "bind_safe_literals")
# DuckDB takes no slot for a literal.
EMITTED = [
    (target, policy)
    for target in zones.TARGETS
    for policy in POLICIES[: 1 if target == "duckdb" else 2]
]
PARIS = zones.PARIS


def _details(document: dict[str, Any]) -> list[tuple[str, str]]:
    return [(b["code"], b["subject"]["detail"]) for b in document["blockers"]]


def _sql(tmp_path: Path, target: str, form: str, policy: str = POLICIES[0]) -> str:
    document = instants.project(
        tmp_path / "project", target, zones.body(form), policy=policy
    )
    assert document["status"] == "VERIFIED", (form, _details(document))
    return str(document["sql"])


def _stored_days(tmp_path: Path, target: str, test: str, lets: str = "") -> str:
    head = zones.LIMITS["filtered"].partition("    where ")[0]
    query = f"{head}{lets}    where {test} and next - day != hours(24)\n    select id, day\n"
    result = instants.project(tmp_path / "project", target, query)
    assert result["status"] == "VERIFIED", result.get("blockers")
    sql = str(result["sql"])
    assert " AS MATERIALIZED (" in sql or "LIMIT 18446744073709551615" in sql
    return re.sub(r'[`"]', "", sql).partition(", p1 ")[0].partition(" WHERE ")[2]


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize(
    "unit", ("year", "quarter", "month", "week", "day", "hour", "minute", "second")
)
def test_only_a_week_truncation_can_fail_before_a_stored_day(
    tmp_path: Path, target: str, unit: str
) -> None:
    guard = f'date_trunc("{unit}", ts) < "2037-12-31 00:00:00"'
    early = _stored_days(tmp_path, target, guard)
    assert ("s0.ts" in early and " < " in early) == (unit != "week")


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_total_truncation_still_checks_its_argument(
    tmp_path: Path, target: str
) -> None:
    guard = 'date_trunc("day", add_months(ts, n)) < "2037-12-31 00:00:00"'
    assert not _stored_days(tmp_path, target, guard)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("depth", (5, 6, 8))
@pytest.mark.parametrize("step", ("{} and {}", "{} or {}", "{} and ({} or id == 20)"))
def test_a_required_column_survives_the_limit_on_a_boolean_copy(
    tmp_path: Path, target: str, depth: int, step: str
) -> None:
    lets = "    let ok0 = n != 0\n"
    for i in range(depth):
        value = step.format(f"ok{i}", f"ok{i}")
        lets += f"    let ok{i + 1} = {value}\n"
    assert "s0.n <>" in _stored_days(tmp_path, target, f"ok{depth}", lets)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
@pytest.mark.parametrize("condition", ("positive and valid", "valid and True"))
def test_a_doubled_guard_keeps_its_terminal_conjunction(
    tmp_path: Path, target: str, condition: str
) -> None:
    lets = "    let valid = n != 0\n    let positive = id > 0\n"
    lets += f"    let ok0 = {condition}\n"
    for i in range(8):
        lets += f"    let ok{i + 1} = ok{i} and ok{i}\n"
    early = _stored_days(tmp_path, target, "ok8", lets)
    assert "s0.n <>" in early
    if "positive" in condition:
        assert "s0.id >" in early


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_test_of_only_one_alternative_does_not_move(
    tmp_path: Path, target: str
) -> None:
    lets = "    let ok0 = n != 0\n"
    for i in range(8):
        lets += f"    let ok{i + 1} = ok{i} or (ok{i} or id == {20 + i})\n"
    assert not _stored_days(tmp_path, target, "ok8", lets)


@pytest.mark.parametrize("form", zones.FORMS)
@pytest.mark.parametrize(("target", "policy"), EMITTED)
def test_a_project_verifies_each_form(
    tmp_path: Path, target: str, form: str, policy: str
) -> None:
    sql = _sql(tmp_path, target, form, policy)
    # A zone is a name that the SQL holds, under both policies.
    assert "'America/New_York'" in sql or "New_York" not in form


@pytest.mark.parametrize("form", (f'local(at, "{PARIS}")', f'instant(ts, "{PARIS}")'))
def test_sqlite_refuses_a_named_zone(tmp_path: Path, form: str) -> None:
    document = instants.project(tmp_path / "project", "sqlite", zones.body(form))
    assert document["status"] == "BLOCKED"
    assert _details(document) == [("PIE-B1003", "time_zone_not_admitted")]
    assert '"UTC"' in document["blockers"][0]["suggestion"]


@pytest.mark.parametrize("form", zones.FORMS)
@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_file_writes_each_form(tmp_path: Path, target: str, form: str) -> None:
    sql = zones.file_sql(tmp_path, target, zones.body(form))
    assert "'America/New_York'" in sql or "New_York" not in form


WINDOW = {
    "local": "9221226120055775808",
    "instant": "9221226292855775808",
}


@pytest.mark.parametrize("call", ("local", "instant"))
def test_mysql_tests_its_window_once(tmp_path: Path, call: str) -> None:
    field = "at" if call == "local" else "ts"
    sql = _sql(tmp_path, "mysql", f'{call}({field}, "{PARIS}")')
    assert sql.count(WINDOW[call]) == 3
    # The server has the rules of the zone, else CONVERT_TZ() gives NULL.
    assert sql.count("CAST(9 AS SIGNED)") == 1


@pytest.mark.parametrize(
    "name",
    (
        *("CET", "EET", "MET", "WET", "EST", "MST", "HST"),
        *("CST6CDT", "EST5EDT", "MST7MDT", "PST8PDT"),
    ),
)
def test_postgres_writes_the_zone_that_a_short_name_links_to(
    tmp_path: Path, name: str
) -> None:
    # PostgreSQL reads the name itself as an abbreviation, one offset for all times, or, without a
    # file of it, as a rule with today's US changes for all years.
    for sql in (
        _sql(tmp_path, "postgres", f'local(at, "{name}")'),
        zones.file_sql(tmp_path, "postgres", zones.body(f'local(at, "{name}")')),
    ):
        assert f"'{name}'" not in sql and re.search(r"'(America|Europe|Pacific)/", sql)


@pytest.mark.parametrize("target", zones.TARGETS)
def test_a_policy_has_its_own_sql_and_the_default_is_the_earlier(
    tmp_path: Path, target: str
) -> None:
    texts = [
        _sql(tmp_path / str(n), target, f'instant(ts, "{PARIS}"{policy})')
        for n, policy in enumerate(("", ', "earlier"', ', "later"', ', "raise"'))
    ]
    assert texts[0] == texts[1]
    assert len(set(texts)) == 3


@pytest.mark.parametrize(
    ("time", "tested"),
    (
        ("until + days(1)", True),
        ('date_trunc("week", last_day)', True),
        ("(add_months(last_day, 1) if last_day < until else until)", True),
        ("now() + hours(1)", True),
        # Nothing in these fails.
        ("until", False),
        ("last_day", False),
        # No value before the query runs.
        ("ts + days(1)", False),
        ("until + hours(n)", False),
    ),
)
def test_duckdb_tests_a_known_time_before_its_instant(
    tmp_path: Path, time: str, tested: bool
) -> None:
    header = "(until: Timestamp)" if "until" in time else ""
    entry = f'last_day: Timestamp = "9999-12-31 00:00:00"\n\nquery result{header}:'
    for number, policy in enumerate(("", ', "later"', ', "raise"')):
        query = zones.body(f'instant({time}, "{PARIS}"{policy})')
        root = tmp_path / str(number)
        document = instants.project(root, "duckdb", query, entry=entry)
        assert document["status"] == "VERIFIED", _details(document)
        assert document["sql"].count(" IS NULL THEN NULL ELSE CASE WHEN ") == tested


@pytest.mark.parametrize(("target", "policy"), EMITTED)
def test_a_zone_and_a_policy_may_have_a_name(
    tmp_path: Path, target: str, policy: str
) -> None:
    # A `let` name of a zone stands for the literal that it holds.
    written = _sql(tmp_path / "a", target, f'instant(ts, "{PARIS}", "later")', policy)
    named = instants.project(
        tmp_path / "b",
        target,
        f'    from rows\n    let zone = "{PARIS}"\n    let way = "later"\n'
        "    select:\n        id\n        v = instant(ts, zone, way)\n",
        policy=policy,
    )
    assert named["status"] == "VERIFIED", _details(named)

    def conversion(sql: str) -> str:
        """What the SQL gives the column `v`, with `x` for each read of the time."""
        value = re.search(r'["`]id["`], (.*?) AS ["`]v["`]', sql)
        assert value is not None, sql
        return re.sub(r'(["`]\w+["`]\.)?["`]\w+["`]', "x", value[1])

    assert conversion(named["sql"]) == conversion(written)


@pytest.mark.parametrize(
    "body",
    (
        f'    where local(at, "{PARIS}") >= "2024-01-01 00:00:00"\n    select id\n',
        f'    let day = date_of(local(at, "{PARIS}"))\n    group by day\n'
        "    select day, c = count(), s = sum(n)\n    order by day\n",
        f'    let l = local(at, "{PARIS}")\n    let i = instant(ts, "{PARIS}")\n'
        "    group by n\n    select n, a = min(l), b = max(i)\n",
        f'    group by n\n    select n, b = instant(max(ts), "{PARIS}")\n',
        f'    select id, v = instant(ts, "{PARIS}")\n    order by v desc, id\n',
        f'    select distinct:\n        v = local(at, "{PARIS}")\n',
        f'    let v = local(at, "{PARIS}")\n    select:\n        id\n'
        "        p = lag(v) window(partition by n order by v, id)\n",
    ),
)
@pytest.mark.parametrize("target", zones.TARGETS)
def test_a_conversion_stands_in_each_clause(
    tmp_path: Path, target: str, body: str
) -> None:
    document = instants.project(tmp_path / "project", target, f"    from rows\n{body}")
    assert document["status"] == "VERIFIED", _details(document)


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_data_rule_of_a_file_converts(tmp_path: Path, target: str) -> None:
    rule = (
        f'check opened:\n    from rows\n    ensure local(at, "{PARIS}") < instant_day\n'
    ).replace("instant_day", f'local(instant(ts, "{zones.TOKYO}", "raise"), "UTC")')
    text = zones.file_text(target, "    from rows\n    select id\n", rule)
    emitted = emit_sql(tmp_path, text, target, "--kind", "check", "--format", "json")
    assert emitted.code == 0, emitted.json["diagnostics"]
    (opened,) = (c for c in emitted.json["checks"] if c["name"] == "opened")
    for sql in (opened["sql"], opened["rows_sql"]):
        assert f"'{PARIS}'" in sql and f"'{zones.TOKYO}'" in sql


@pytest.mark.parametrize("target", ("postgres", "mysql"))
def test_a_table_may_convert_what_another_converted(
    tmp_path: Path, target: str
) -> None:
    # Each table reads its time up to 24 times from the one before: the servers merge them.
    before = "".join(
        f"table t{n}:\n    from {'rows' if n == 0 else f't{n - 1}'}\n    select:\n"
        f'        id\n        ts = local(instant(ts, "{zone}", "raise"), "UTC")\n'
        for n, zone in enumerate((PARIS, zones.TOKYO, zones.NEW_YORK))
    )
    assert zones.file_sql(tmp_path, target, "    from t2\n    select id, ts\n", before)
