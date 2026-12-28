"""`local` and `instant` in named zones through `execute()`: Python's answers on `duckdb_arrow`
and what every failure is called. The servers' answers are in the replay fixture of
`test_sql_time_engine_replay.py`."""

from __future__ import annotations

from datetime import UTC, datetime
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


def _run(root: Path, form: str, rows: tuple[tuple[Any, ...], ...]) -> list[Any]:
    # Collect every case even on the Arrow-free runner.
    pa = pytest.importorskip("pyarrow")
    # `project` writes the files; the compiled query comes from the same ones.
    instants.project(root, "duckdb", zones.body(form))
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
        parameters=None,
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
