"""`local` and `instant` in named zones through `execute()`: Python's answers on `duckdb_arrow`
and what every failure is called. The servers' answers are in the replay fixture of
`test_sql_time_engine_replay.py`."""

from __future__ import annotations

from datetime import UTC, datetime, timedelta
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_instants as instants
import _pietto_sql_zones as zones
from pietto import execution


def _table(pa: Any, rows: tuple[tuple[Any, ...], ...]) -> Any:
    zoned = pa.timestamp("us", tz="UTC")
    types = {"Int": pa.int64(), "Instant": zoned, "Timestamp": pa.timestamp("us")}
    columns = {}
    for at, (name, kind, _nullable) in enumerate(instants.FIELDS):
        values = [row[at] for row in rows]
        if kind == "Instant":
            values = [v and v.replace(tzinfo=UTC) for v in values]
        columns[name] = pa.array(values, type=types[kind])
    return pa.table(columns)


def _run(
    root: Path,
    form: str,
    rows: tuple[tuple[Any, ...], ...],
    *,
    entry: str = "query result:",
    where: str = "",
    parameters: dict[str, Any] | None = None,
) -> list[Any]:
    # Collect every case even on the Arrow-free runner.
    pa = pytest.importorskip("pyarrow")
    # `project` writes the files; the compiled query comes from the same ones.
    query = zones.body(form).replace("    select:", f"{where}    select:", 1)
    instants.project(root, "duckdb", query, entry=entry)
    query = execution.compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    handle = execution.execute(
        query,
        route="duckdb_arrow",
        access=execution.DuckDBArrowInput("rows", _table(pa, rows)),
        premise=None,
        parameters=parameters,
    )
    with handle as result:
        found = [row for batch in result for row in pa.record_batch(batch).to_pylist()]
    return [row["v"] for row in sorted(found, key=lambda row: row["id"])]


def _utc(value: Any) -> Any:
    aware = isinstance(value, datetime) and value.tzinfo is not None
    return value.astimezone(UTC).replace(tzinfo=None) if aware else value


@pytest.mark.parametrize("form", zones.FORMS)
def test_duckdb_gives_pythons_answers(tmp_path: Path, form: str) -> None:
    answers = {row[0]: zones.expected("duckdb", form, row) for row in zones.ROWS}
    good = tuple(
        row for row in zones.ROWS if not isinstance(answers[row[0]], instants.Outside)
    )
    found = _run(tmp_path / "good", form, good)
    assert [_utc(value) for value in found] == [answers[row[0]] for row in good]


@pytest.mark.parametrize("form", list(zones.FORMS)[:10])
def test_duckdb_names_each_failure(tmp_path: Path, form: str) -> None:
    for row in (*zones.ROWS, *zones.OUTSIDE):
        answer = zones.expected("duckdb", form, row)
        root = tmp_path / f"{row[0]}-{row[1]:%Y%m%d%H%M%S%f}"
        if not isinstance(answer, instants.Outside):
            assert [_utc(value) for value in _run(root, form, (row,))] == [answer]
            continue
        with pytest.raises(execution.AttemptFailed) as caught:
            _run(root, form, (row,))
        failure = caught.value.failure
        assert (failure.code, failure.detail) == ("PIE-R3003", str(answer))


UNTIL = "query result(until: Timestamp):"
LAST_DAY = 'last_day: Timestamp = "9999-12-31 00:00:00"\n\nquery result:'


@pytest.mark.parametrize("policy", ("", ', "later"', ', "raise"'))
@pytest.mark.parametrize(
    ("entry", "moved", "fails"),
    (
        (LAST_DAY, "last_day + days(1)", True),
        (UNTIL, "until + days(40)", True),
        (UNTIL, "until - days(1)", False),
    ),
    ids=("constant", "parameter", "in range"),
)
def test_duckdb_checks_a_time_that_it_knows_before_it_runs(
    tmp_path: Path, entry: str, moved: str, fails: bool, policy: str
) -> None:
    """DuckDB makes one constant of both branches of such an `instant`."""
    parameters = {"until": datetime(9999, 12, 1)} if entry == UNTIL else None
    value = f'instant({moved}, "{zones.PARIS}"{policy})'
    later = f'{value} > instant("2024-01-01 00:00:00", "UTC")'
    # The midnight in Paris before `until`.
    midnight = datetime(9999, 11, 29, 23)
    for number, (form, where, answer) in enumerate(
        (
            (value, "", midnight),
            (f'local({value}, "UTC")', "", midnight),
            (f"{value} + hours(1)", "", midnight + timedelta(hours=1)),
            (later, "", True),
            # A filter drops no row in place of the failure.
            ("id", f"    where {later}\n", zones.ROWS[0][0]),
        )
    ):
        root = tmp_path / str(number)
        try:
            found = _run(
                root,
                form,
                zones.ROWS[:1],
                entry=entry,
                where=where,
                parameters=parameters,
            )
        except execution.AttemptFailed as caught:
            assert fails, form
            assert caught.failure.detail == "timestamp_out_of_range"
        else:
            assert not fails, (form, found)
            assert [_utc(item) for item in found] == [answer]
