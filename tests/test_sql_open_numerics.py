"""A `Decimal` field over a PostgreSQL `numeric` that states no digits: tests, keys and aggregates read
the column as it is, and each value that leaves it is checked against the field, never rounded."""

from __future__ import annotations

import json
from pathlib import Path
import re
from typing import Any

import pytest

import _pietto_sql_emission as probe

FIELDS = (
    ("id", "Int", False),
    ("g", "Int", True),
    ("amount", "Decimal(20, 4)", True),
    ("price", "Decimal(12, 2)", True),
    ("f", "Float", True),
)


def _stored(precision: int, scale: int, *, open_: bool) -> dict[str, Any]:
    digits = {"precision": precision, "scale": scale}
    storage = dict.fromkeys(digits) if open_ else digits
    return {
        "storage": {"kind": "pg_numeric", **storage},
        "nullable": True,
        "domain": {"kind": "decimal", **digits},
    }


def _document(
    directory: Path, body: str, *, open_: bool = True, before: str = ""
) -> dict[str, Any]:
    _, data = probe.temporal_case(
        directory,
        "postgres",
        body,
        fields=FIELDS,
        entry=before + "query result:",
        representations={
            "amount": _stored(20, 4, open_=open_),
            "price": _stored(12, 2, open_=False),
        },
    )
    return json.loads(data)


def _sql(directory: Path, body: str) -> str:
    document = _document(directory, body)
    assert document["status"] == "VERIFIED", document.get("blockers")
    return document["sql"]


def _checked(value: str, precision: int = 20, scale: int = 4) -> str:
    cast = f" AS pg_catalog.numeric({precision}, {scale}))"
    return (
        f"CASE WHEN {value} <> round({value}, {scale}) OR abs({value}) >= "
        f"1e{precision - scale} THEN CAST((SELECT 'Pietto Decimal misfit: 0/2!')"
        f" || ''{cast} ELSE CAST({value}{cast} END"
    )


def _plain(sql: str) -> str:
    """The SQL with each checked read as `[column]` and each checked total as `[SUM(column)]`."""
    column = r'"\w+"\."\w+"'
    read = rf"(COALESCE\(SUM\({column}\), 0\)|\w+\({column}\)|{column})"
    text = (
        rf"CASE WHEN {read} <> round\(\1, \d+\) OR abs\(\1\) >= 1e\d+ THEN CAST\(\(SELECT "
        r"'[^']*'\) \|\| '' AS [^)]*\)\) ELSE CAST\(\1 AS [^)]*\)\) END"
    )
    return re.sub(text, lambda m: f"[{m[1]}]", sql)


def test_a_value_that_leaves_the_column_is_checked(tmp_path: Path) -> None:
    sql = _sql(tmp_path / "p", "    from rows\n    select id, amount\n")
    column = _checked('"s0"."amount"')
    assert f'{column} AS "amount"' in sql


BARE = {
    "amount > 1.5": '("s0"."amount" > ',
    "amount in (1, 2.5)": '("s0"."amount" IN (',
    "1 <= amount <= price": 'AND "s0"."price"',
    "amount is None": '("s0"."amount" IS NULL)',
    "not (amount == price)": '("s0"."amount" = "s0"."price")',
}


@pytest.mark.parametrize("test", BARE)
def test_a_test_beside_an_exact_number_reads_the_column_as_it_is(
    tmp_path: Path, test: str
) -> None:
    sql = _sql(tmp_path / "p", f"    from rows\n    where {test}\n    select id\n")
    assert BARE[test] in sql
    assert "misfit" not in sql


CHECKED = {
    # A Float and an operation take the value of the field.
    "amount > f": "CAST([",
    "amount * 2 > 10": '(["s0"."amount"] * ',
}


@pytest.mark.parametrize("test", CHECKED)
def test_a_value_that_is_converted_is_checked_first(tmp_path: Path, test: str) -> None:
    sql = _sql(tmp_path / "p", f"    from rows\n    where {test}\n    select id\n")
    assert CHECKED[test] in _plain(sql)


def test_keys_and_aggregates_read_the_stored_values(tmp_path: Path) -> None:
    body = """    from rows
    group by g
    select g, s = sum(amount), lo = min(amount), hi = max(amount), n = count(amount), d = count_distinct(amount)
"""
    sql = _plain(_sql(tmp_path / "p", body))
    column = '"s0"."amount"'
    for part in (
        f"[COALESCE(SUM({column}), 0)] AS",
        f"[MIN({column})] AS",
        f"[MAX({column})] AS",
        f", COUNT({column}) AS",
        f"COUNT(DISTINCT {column}) AS",
    ):
        assert part in sql
    body = "    from rows\n    group by amount\n    select amount, n = count()\n"
    assert sql_ends(_sql(tmp_path / "q", body), 'GROUP BY "s0"."amount"')


def sql_ends(sql: str, clause: str) -> bool:
    """Whether the first relation ends with `clause`."""
    return f"{clause})" in sql


def test_a_total_is_checked_against_its_own_digits(tmp_path: Path) -> None:
    body = "    from rows\n    group by g\n    select g, s = sum(amount)\n"
    total = _checked('COALESCE(SUM("s0"."amount"), 0)', 38)
    assert total in _sql(tmp_path / "p", body)


@pytest.mark.parametrize(
    "average", ["avg(amount)", "round(avg(amount), 2)"], ids=["avg", "round"]
)
def test_an_average_checks_its_total(tmp_path: Path, average: str) -> None:
    body = f"    from rows\n    group by g\n    select g, a = {average}\n"
    sql = _plain(_sql(tmp_path / "p", body))
    assert '[SUM("s0"."amount")]' in sql
    assert 'COUNT("s0"."amount")' in sql


def test_a_window_orders_by_the_stored_value_and_gives_a_checked_one(
    tmp_path: Path,
) -> None:
    body = """    from rows
    select id, p = lag(amount) window(partition by amount order by amount, id)
"""
    sql = _plain(_sql(tmp_path / "p", body))
    assert (
        'LAG(["s0"."amount"]) OVER (PARTITION BY "s0"."amount" ORDER BY "s0"."amount"'
        in sql
    )


def test_a_distinct_is_ordered_by_what_it_selects(tmp_path: Path) -> None:
    body = (
        "    from rows\n    select distinct amount\n    order by amount\n    limit 5\n"
    )
    sql = _plain(_sql(tmp_path / "p", body))
    assert 'SELECT DISTINCT ["t0"."c0"] AS "amount"' in sql
    assert 'ORDER BY ["t0"."c0"] ASC' in sql


def test_no_check_stands_where_the_column_states_its_digits(tmp_path: Path) -> None:
    body = "    from rows\n    select id, amount, d = amount - price\n"
    document = _document(tmp_path / "p", body, open_=False)
    assert "CASE" not in document["sql"]


@pytest.mark.parametrize(
    "storage",
    [
        {"kind": "pg_numeric", "precision": None, "scale": 4},
        {"kind": "pg_numeric", "precision": 20, "scale": None},
        {"kind": "my_decimal", "precision": None, "scale": None},
    ],
    ids=["precision", "scale", "mysql"],
)
def test_only_a_numeric_states_no_digits_at_all(
    tmp_path: Path, storage: dict[str, Any]
) -> None:
    given = _stored(20, 4, open_=True) | {"storage": storage}
    _, data = probe.temporal_case(
        tmp_path / "p",
        "postgres" if storage["kind"] == "pg_numeric" else "mysql",
        "    from rows\n    select id\n",
        fields=FIELDS[:3],
        entry="query result:",
        representations={"amount": given},
    )
    document = json.loads(data)
    assert document["status"] == "INPUT_REJECTED"
    assert [error["path"] for error in document["cli_errors"]] == [
        "sources/0/fields/2/representation/storage"
    ]


@pytest.mark.parametrize(
    "operation",
    ["union all", "union distinct", "intersect distinct", "except distinct"],
)
def test_a_filtered_set_operand_keeps_its_digits(
    tmp_path: Path, operation: str
) -> None:
    before = f"""table p:
    from rows
    where g is None
    select amount

table q:
    from rows
    select amount

table both:
    {operation}:
        from p
        from q

"""
    body = "    from both\n    group by amount\n    select amount, n = count()\n"
    document = _document(tmp_path / "p", body, before=before)
    assert document["status"] == "VERIFIED", document.get("blockers")
    # An outer CASE with an untyped NULL loses the typmod even if both operands agree.
    sql = _plain(document["sql"])
    assert document["sql"].count("Pietto Decimal misfit:") == 2
    if operation == "except distinct":
        # PostgreSQL keeps the filter inside the operand and pushes no test into EXCEPT.
        assert "CAST(CASE WHEN " not in sql
        assert document["sql"].count(" AS pg_catalog.numeric(20, 4))") == 4
    else:
        assert "CAST(CASE WHEN " in sql
        assert "END AS pg_catalog.numeric(20, 4))" in sql
