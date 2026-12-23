"""The SQL each target emits for a read of a single-file top-level constant,
and for a `--set` value."""

from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli_public
from _pietto_semantic_constants import CONSTANTS, QUERY, SHAPE

SELECT = {
    "postgres": (
        'SELECT\n    "id" AS "id",\n'
        "    DATE '2024-01-31' AS \"as_of\",\n"
        "    TIMESTAMP '2024-01-31 08:30:00.250000' AS \"stamped\",\n"
        "    E'it''s \\\\ ok' AS \"tag\",\n"
        '    TRUE AS "on",\n'
        '    "amount" + (-1.5) AS "shifted",\n'
        '    CAST("at" AS date) = DATE \'2024-01-31\' AS "same_day",\n'
    ),
    "mysql": (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */\n    `id` AS `id`,\n"
        "    DATE '2024-01-31' AS `as_of`,\n"
        "    TIMESTAMP '2024-01-31 08:30:00.250000' AS `stamped`,\n"
        "    _utf8mb4 X'69742773205c206f6b' AS `tag`,\n"
        "    TRUE AS `on`,\n"
        "    `amount` + (-1.5) AS `shifted`,\n"
        "    DATE(`at`) = DATE '2024-01-31' AS `same_day`,\n"
    ),
}


def _emit(directory: Path, source: str, dialect: str, *settings: str) -> Any:
    options = [option for setting in settings for option in ("--set", setting)]
    run = cli_public.emit_sql(directory, source, dialect, "--format", "json", *options)
    assert run.err == b""
    return run.json


def _sql(directory: Path, source: str, dialect: str, *settings: str) -> str:
    result = _emit(directory, source, dialect, *settings)
    assert (result["ok"], result["diagnostics"]) == (True, []), result
    (artifact,) = result["artifacts"]
    return artifact["sql"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_each_read_emits_its_literal_of_the_declared_type(
    dialect: str, tmp_path: Path
) -> None:
    sql = _sql(tmp_path, SHAPE.format(dialect=dialect) + CONSTANTS + QUERY, dialect)

    assert sql.startswith(SELECT[dialect])
    quote = '"' if dialect == "postgres" else "`"
    assert (
        f"WHERE ((({quote}day{quote} <= DATE '2024-01-31') AND "
        f"({quote}at{quote} < TIMESTAMP '2024-01-31 08:30:00.250000')) AND "
        f"({quote}paid{quote} = TRUE)) AND ({quote}amount{quote} > (-1.5))"
    ) in sql
    assert ".`day` > DATE '2024-01-31'" in sql or ".\"day\" > DATE '2024-01-31'" in sql
    assert sql.endswith("LIMIT 3")


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_set_values_emit_the_bytes_of_the_same_source_values(
    dialect: str, tmp_path: Path
) -> None:
    source = SHAPE.format(dialect=dialect) + CONSTANTS + QUERY
    written = (
        source.replace('"2024-01-31"', '"2024-02-29"')
        .replace('"2024-01-31 08:30:00.25"', '"2024-02-29 23:59:59"')
        .replace("it's \\\\ ok", "EU")
        .replace("= True", "= False")
        .replace("= 3\n", "= 1_000\n")
        .replace("= -1.5", "= 2.0")
    )
    settings = (
        "cutoff=2024-02-29",
        "stamp=2024-02-29 23:59:59",
        "label=EU",
        "flag=false",
        "limit_n=1_000",
        "lo=2.0",
    )

    overridden = _sql(tmp_path, source, dialect, *settings)

    assert overridden == _sql(tmp_path, written, dialect)
    assert "DATE '2024-02-29'" in overridden and "LIMIT 1000" in overridden
    # A MySQL Timestamp literal always has six digits, so it is DATETIME(6).
    fraction = ".000000" if dialect == "mysql" else ""
    assert f"TIMESTAMP '2024-02-29 23:59:59{fraction}'" in overridden
    # A negative value reads as the same source value, down to its diagnostics.
    negative = _emit(tmp_path, source, dialect, "limit_n=-7")
    assert (
        negative["diagnostics"]
        == _emit(tmp_path, source.replace("= 3\n", "= -7\n"), dialect)["diagnostics"]
    )
    assert [item["code"] for item in negative["diagnostics"]] == ["PIE-S2307"]


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_negative_zero_reads_as_written(dialect: str, tmp_path: Path) -> None:
    query = (
        "query q:\n    from events\n    select:\n        id\n"
        "        flipped = -{v}\n        scaled = amount * {v}\n"
    )
    shape = SHAPE.format(dialect=dialect)
    written = _sql(tmp_path, shape + query.format(v="(-0.0)"), dialect)

    for constant, settings in (("-0.0", ()), ("1.0", ("flip=-0.0",))):
        source = shape + f"flip: Float = {constant}\n\n" + query.format(v="flip")
        sql = _sql(tmp_path, source, dialect, *settings)
        # PostgreSQL would read `--0.0` as a comment and drop the column.
        assert sql == written and "--" not in sql
