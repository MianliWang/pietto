"""What database servers returned for the calendar calls, judged without one.

`tests/fixtures/time/engine_replay_v1.json` holds, for each target, the values
of every form of `tests/_pietto_sql_time.py` over its rows, with the sha256 of
the SQL that ran, and the failure of each row whose result leaves the civil
range. `duration_replay_v1.json` holds the same for the forms of
`tests/_pietto_sql_durations.py`, and of rows with an infinite time, which a column
of PostgreSQL can hold and a `Timestamp` or a `Date` is not. `instant_replay_v1.json` holds it
for the forms of `tests/_pietto_sql_instants.py`, for each storage of an `Instant`, and
`zone_replay_v1.json` for those of `tests/_pietto_sql_zones.py`. No command regenerates them (`docs/spec/golden-fixture-policy-v1.md`)."""

from __future__ import annotations

from datetime import date, datetime
from decimal import Decimal
from hashlib import sha256
import json
from pathlib import Path
import re
from typing import Any

import pytest

import _pietto_sql_durations as durations
import _pietto_sql_instants as instants
import _pietto_sql_time as forms
import _pietto_sql_zones as zones
from pietto.execution import compile_query

FIXTURES = Path(__file__).parent / "fixtures/time"
REPLAY = json.loads((FIXTURES / "engine_replay_v1.json").read_text("utf-8"))
DURATIONS = json.loads((FIXTURES / "duration_replay_v1.json").read_text("utf-8"))
INSTANTS = json.loads((FIXTURES / "instant_replay_v1.json").read_text("utf-8"))
ZONES = json.loads((FIXTURES / "zone_replay_v1.json").read_text("utf-8"))
# The carrier each server names for a result: by its type OID on PostgreSQL, by
# the type of the column that the protocol gives on MySQL.
CARRIERS = {
    "postgres": {20: int, 1082: date, 1114: datetime, 1700: Decimal},
    "mysql": {8: int, 10: date, 12: datetime, 246: Decimal},
}
FAILURE = {
    date: "Pietto Date out of range: the result is outside 1000-01-01 to 9999-12-31;"
    " filter the rows first",
    datetime: "Pietto Timestamp out of range: the result is outside 1000-01-01 to"
    " 9999-12-31 23:59:59.499999; filter the rows first",
}


def _saved(value: Any) -> Any:
    if isinstance(value, Decimal):
        return f"{value:f}"
    return value.isoformat() if isinstance(value, date) else value


def test_the_replay_ran_on_the_rows_of_the_forms() -> None:
    for replay, failing in ((REPLAY, forms.FAILING), (DURATIONS, durations.FAILING)):
        assert replay["format"] == "pietto.time.engine-replay.v1"
        assert replay["fields"] == [name for name, _, _ in forms.FIELDS]
        assert replay["rows"] == [[_saved(v) for v in row] for row in forms.ROWS]
        assert replay["failing"] == {
            name: [_saved(v) for v in row] for name, row in failing.items()
        }


@pytest.mark.parametrize("dialect", sorted(REPLAY["targets"]))
def test_each_time_replay_binds_the_bytes_it_ran(tmp_path: Path, dialect: str) -> None:
    """A saved value counts only while the tree emits the SQL that ran, and it is Python's."""
    cells = REPLAY["targets"][dialect]["cells"]
    assert [cell["form"] for cell in cells] == list(forms.FORMS)
    for number, cell in enumerate(cells):
        form = cell["form"]
        query = forms.body(form)
        emitted = {
            "file": forms.file_sql(tmp_path, dialect, query),
            "project": forms.project(tmp_path / str(number), dialect, query)["sql"],
        }
        assert cell["sql_sha256"] == {
            mode: sha256(sql.encode()).hexdigest() for mode, sql in emitted.items()
        }, form
        expected = [forms.expected(form, row) for row in forms.ROWS]
        assert cell["values"] == [_saved(value) for value in expected], form
        carrier = CARRIERS[dialect][cell["type"]]
        assert {type(value) for value in expected} <= {carrier, type(None)}, form


@pytest.mark.parametrize("dialect", sorted(REPLAY["targets"]))
def test_a_project_states_the_range_of_each_part_and_a_route_takes_it(
    tmp_path: Path, dialect: str
) -> None:
    """`execute()` refuses a value outside the range that the document states."""
    for number, form in enumerate(forms.FORMS):
        for policy in ("preserve", "bind-safe"):
            root = tmp_path / f"{number}-{policy}"
            document = forms.project(
                root,
                dialect,
                forms.body(form),
                policy.replace("-", "_") + "_literals",
            )
            domain = document["columns"][1]["representation"]["domain"]
            bounds = forms.RANGES.get(form.partition("(")[0])
            if bounds is None:
                assert domain["kind"] in {"date", "timestamp"}, form
            else:
                low, high = bounds
                assert domain == {
                    "kind": "int_range",
                    "min": str(low),
                    "max": str(high),
                }, form
            compile_query(
                root,
                module="main.pietto",
                kind="query",
                name="result",
                dialect=dialect,
                emission_contract="contract.json",
                literal_policy=policy,
            )


@pytest.mark.parametrize("dialect", sorted(REPLAY["targets"]))
@pytest.mark.parametrize("name", sorted(forms.FAILING))
def test_a_result_outside_the_calendar_failed_by_name(dialect: str, name: str) -> None:
    saved = REPLAY["targets"][dialect]["failing"][name]
    assert list(saved) == list(forms.FORMS)
    failed = set()
    for form, result in saved.items():
        try:
            assert result == {
                "value": _saved(forms.expected(form, forms.FAILING[name]))
            }
        except OverflowError:
            failed.add(form)
            # The first call that fails is the one that names the type.
            of_a_date = "add_months(d," in form or form == 'date_trunc("week", d)'
            code, message = result["error"]
            if dialect == "mysql":
                number = 6 if of_a_date else 7
                raised = f"signed) + cast({number} as signed))'"
                if "add_months(d," in form:  # Its guard is a sum of days.
                    raised = "'(9223372036854775801 + ((to_days("
                assert code == 1690, form
                assert raised in message, form
                continue
            assert code in {"22P02", "22007"}, form
            assert FAILURE[date if of_a_date else datetime] in message, form
    assert len(failed) >= 4


def test_a_condition_before_the_call_holds_as_a_test_inside_it_does(
    tmp_path: Path,
) -> None:
    """PostgreSQL tests `add_months` first, but not before the CASE around it: until `0.2.8` this
    failed for the row that the other condition excludes."""
    saved = REPLAY["targets"]["postgres"]["filtered"]
    for name, query in forms.FILTERED.items():
        assert saved[name]["sql_sha256"] == {
            mode: sha256(sql.encode()).hexdigest()
            for mode, sql in {
                "file": forms.file_sql(tmp_path, "postgres", query),
                "project": forms.project(tmp_path / name, "postgres", query)["sql"],
            }.items()
        }, name
    kept = []
    for row in forms.ROWS:
        value: dict[str, Any] = dict(
            zip((name for name, _, _ in forms.FIELDS), row, strict=True)
        )
        if value["ts"].year < 9999 and value["tn"] is not None:
            if forms.add_months(value["ts"], 1) > value["tn"]:
                kept.append(value["id"])
    assert saved["beside"]["ids"] == saved["inside"]["ids"] == kept != []


# How the sum begins that MySQL quotes for each failure.
RAISED = {
    "duration_overflow": "BIGINT value is out of range in '(8223372036854775808 ",
    "date_out_of_range": "BIGINT value is out of range in '(9223372036851488626 ",
    "timestamp_out_of_range": "BIGINT value is out of range in '(8939359512055275808 ",
    "duration_division_by_zero": "BIGINT UNSIGNED value is out of range in '(1 + ~(",
}


def _of_a_duration(dialect: str, form: str, row: tuple[Any, ...], saved: Any) -> Any:
    """Python's answer for a saved value or failure, which it must be."""
    failures = {
        "duration_overflow": "Pietto Duration overflow: the result is outside"
        " -999999999999.999999 to 999999999999.999999 seconds; filter the rows first",
        "date_out_of_range": FAILURE[date],
        "timestamp_out_of_range": FAILURE[datetime],
        "duration_division_by_zero": "Pietto Duration division by zero: a divisor was 0;"
        " divide by nullif(n, 0) to get None",
    }
    try:
        value = durations.expected(form, row)
    except durations.Outside as word:
        code, message = saved["error"]
        if dialect == "mysql":
            assert code == 1690 and RAISED[str(word)] in message, form
        else:
            assert code in {"22P02", "22007"} and failures[str(word)] in message, form
        return None
    assert saved == _saved(value), (form, row)
    return value


@pytest.mark.parametrize("dialect", ("mysql", "postgres"))
def test_each_duration_replay_binds_the_bytes_it_ran(
    tmp_path: Path, dialect: str
) -> None:
    """As for the calendar forms, over the rows and over the rows that fail."""
    target = DURATIONS["targets"][dialect]
    carriers = CARRIERS[dialect] | ({16: bool} if dialect == "postgres" else {})
    assert [cell["form"] for cell in target["cells"]] == list(durations.FORMS_AND_FAILS)
    failed = set()
    for number, cell in enumerate(target["cells"]):
        form = cell["form"]
        query = forms.body(form)
        emitted = {
            "file": forms.file_sql(tmp_path, dialect, query),
            "project": forms.project(tmp_path / str(number), dialect, query)["sql"],
        }
        assert cell["sql_sha256"] == {
            mode: sha256(sql.encode()).hexdigest() for mode, sql in emitted.items()
        }, form
        values = [
            _of_a_duration(dialect, form, row, saved)
            for row, saved in zip(forms.ROWS, cell["values"], strict=True)
        ]
        # MySQL gives a test as 0 or 1.
        found = {
            int if dialect == "mysql" and type(v) is bool else type(v) for v in values
        }
        assert found <= {carriers[cell["type"]], type(None)}, form
        for name, row in durations.FAILING.items():
            saved = target["failing"][name][form]
            _of_a_duration(dialect, form, row, saved.get("value", saved))
            if "error" in saved:
                failed.add(form)
    assert set(durations.FAILS) <= failed


@pytest.mark.parametrize("dialect", ("mysql", "postgres"))
def test_each_average_replay_binds_the_bytes_it_ran(
    tmp_path: Path, dialect: str
) -> None:
    target = DURATIONS["targets"][dialect]
    assert list(target["averages"]) == list(durations.AVERAGES)
    for query, cells in target["averages"].items():
        text = durations.AVERAGES[query]
        assert list(cells) == list(durations.AVERAGED)
        for form, cell in cells.items():
            entry = durations.SPANS.format(form=form)
            root = tmp_path / query / form
            emitted = {
                "file": forms.file_sql(tmp_path, dialect, text, entry),
                "project": forms.project(root, dialect, text, entry=entry)["sql"],
            }
            assert cell["sql_sha256"] == {
                mode: sha256(sql.encode()).hexdigest() for mode, sql in emitted.items()
            }, form
            assert CARRIERS[dialect][cell["type"]] is int
            answers = durations.averages(query, form, forms.ROWS)
            assert {key: value for key, value in cell["values"]} == answers, form


def test_an_infinite_time_never_becomes_none() -> None:
    """The statement fails, or `date_bin` gives the infinite value, which a route refuses."""
    infinite = DURATIONS["targets"]["postgres"]["infinite"]
    moves = {"ts + hours(-1)", "hours(-1) + tn", "tn - minutes(m)"}
    moves |= {"ts + microseconds(n)", "ts - microseconds(-1)"}
    for (word, fields), read in durations.INFINITE.items():
        saved = infinite[f"{word} in {' and '.join(fields)}"]
        assert list(saved) == read
        for form, result in saved.items():
            if "value" in result:
                assert (form[:8], result["value"]) == ("date_bin", word), form
            else:
                assert form not in moves or FAILURE[datetime] in result["error"][1]


@pytest.mark.parametrize(
    ("dialect", "storage"),
    [
        (dialect, at)
        for dialect in sorted(INSTANTS["targets"])
        for at in range(len(instants.STORAGES[dialect]))
    ],
)
def test_each_instant_replay_binds_the_bytes_it_ran(
    tmp_path: Path, dialect: str, storage: int
) -> None:
    assert INSTANTS["fields"] == [name for name, _, _ in instants.FIELDS]
    assert INSTANTS["rows"] == [[_saved(v) for v in row] for row in instants.ROWS]
    target = INSTANTS["targets"][dialect]
    assert list(target["cells"]) == [s["kind"] for s in instants.STORAGES[dialect]]
    cells = list(target["cells"].values())[storage]
    assert [cell["form"] for cell in cells] == list(instants.FORMS)
    raised = {
        "postgres": "Pietto Instant out of range: the result is outside 1000-01-01 to"
        " 9999-12-31 23:59:59.499999 in UTC; filter the rows first",
        "mysql": "BIGINT value is out of range in '(8939359512055275807 ",
    }
    carrier = {"postgres": 1184, "mysql": 12}[dialect]
    failed = 0
    for number, cell in enumerate(cells):
        form = cell["form"]
        emitted = {
            "file": instants.file_sql(tmp_path, dialect, form),
            "project": instants.form_project(
                tmp_path / str(number), dialect, form, storage
            )["sql"],
        }
        assert cell["sql_sha256"] == {
            mode: sha256(sql.encode()).hexdigest() for mode, sql in emitted.items()
        }, form
        rows = instants.rows_of(dialect, storage)
        for row, saved in zip(rows, cell["values"], strict=True):
            value = instants.expected(form, row)
            if isinstance(value, instants.Outside):
                failed += 1
                assert str(value) == "instant_out_of_range"
                assert raised[dialect] in saved["error"][1], form
            else:
                assert saved == _saved(value), (form, row)
        if form in instants.INSTANT_FORMS:
            assert cell["type"] == carrier, form
    assert (failed > 0) == (storage == 0)


# What each server says where a conversion between time zones fails.
CONVERSION = {
    "timestamp_out_of_range": FAILURE[datetime],
    "instant_out_of_range": "Pietto Instant out of range: the result is outside"
    " 1000-01-01 to 9999-12-31 23:59:59.499999 in UTC; filter the rows first",
    "local_time_missing": "Pietto local time missing: the zone skips this time;"
    ' pass "earlier" or "later"',
    "local_time_duplicate": "Pietto local time duplicate: the zone shows this time"
    ' twice; pass "earlier" or "later"',
}
CONVERSION_1690 = {
    "local_time_missing": ("'(cast(9223372036854775807 as signed) + cast(10 as",),
    "local_time_duplicate": ("'(cast(9223372036854775807 as signed) + cast(11 as",),
    "time_zone_out_of_range": ("'(9221226120055775808 +", "'(9221226292855775808 +"),
}


def _failed_as(dialect: str, word: str, saved: Any) -> bool:
    code, message = saved["error"]
    if dialect == "mysql":
        return code == 1690 and any(text in message for text in CONVERSION_1690[word])
    return code == "22007" and CONVERSION[word] in message


@pytest.mark.parametrize("dialect", sorted(ZONES["targets"]))
def test_each_zone_replay_binds_the_bytes_it_ran(tmp_path: Path, dialect: str) -> None:
    assert ZONES["fields"] == [name for name, _, _ in instants.FIELDS]
    for name, rows in (("rows", zones.ROWS), ("outside", zones.OUTSIDE)):
        assert ZONES[name] == [[_saved(v) for v in row] for row in rows]
    cells = ZONES["targets"][dialect]["cells"]
    assert [cell["form"] for cell in cells] == list(zones.FORMS)
    failed = set()
    for number, cell in enumerate(cells):
        form = cell["form"]
        query = zones.body(form)
        project = instants.project(tmp_path / str(number), dialect, query)
        emitted = {
            "file": zones.file_sql(tmp_path, dialect, query),
            "project": project["sql"],
        }
        assert cell["sql_sha256"] == {
            mode: sha256(sql.encode()).hexdigest() for mode, sql in emitted.items()
        }, form
        rows = (*zones.ROWS, *zones.OUTSIDE)
        for row, saved in zip(rows, cell["values"] + cell["outside"], strict=True):
            value = zones.expected(dialect, form, row)
            if isinstance(value, instants.Outside):
                failed.add(str(value))
                assert _failed_as(dialect, str(value), saved), (form, row, saved)
            else:
                assert saved == _saved(value), (form, row)
    words = CONVERSION if dialect == "postgres" else CONVERSION_1690
    assert failed == set(words)


def test_an_infinite_time_has_no_zone_but_a_named_failure() -> None:
    """A PostgreSQL column can hold one, and no server subtracts it from itself."""
    for cell in ZONES["targets"]["postgres"]["cells"]:
        read = {"at", "bt", "ts"} & set(re.findall(r"\w+", cell["form"]))
        assert list(cell["infinite"]) == list(zones.INFINITE)
        for saved in cell["infinite"].values():
            assert ("error" in saved) == bool(read), cell["form"]
            assert not read or any(
                _failed_as("postgres", word, saved)
                for word in ("timestamp_out_of_range", "instant_out_of_range")
            )


@pytest.mark.parametrize("dialect", sorted(ZONES["targets"]))
@pytest.mark.parametrize("name", sorted(zones.LIMITS))
def test_a_conversion_of_a_row_that_a_query_leaves_out_does_not_fail(
    tmp_path: Path, dialect: str, name: str
) -> None:
    kept, left_out = zones.LIMITED
    assert ZONES["limited"] == [[_saved(v) for v in row] for row in zones.LIMITED]
    saved = ZONES["targets"][dialect]["limited"][name]
    query = zones.LIMITS[name]
    assert saved["sql_sha256"] == {
        mode: sha256(sql.encode()).hexdigest()
        for mode, sql in {
            "file": zones.file_sql(tmp_path, dialect, query),
            "project": instants.project(tmp_path / "project", dialect, query)["sql"],
        }.items()
    }
    convert = {
        "local": lambda row: zones.local(dialect, row[1], zones.TOKYO),
        "instant": lambda row: zones.instant(dialect, row[3], zones.NEW_YORK, "raise"),
        # The day of the row has 24 hours, in microseconds.
        "filtered": lambda row: (
            zones.local(dialect, row[1], zones.PARIS) and 24 * 3_600_000_000
        ),
    }[name]
    assert saved["values"] == [_saved(convert(kept))]
    with pytest.raises(instants.Outside):
        convert(left_out)
