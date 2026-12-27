"""Authored QUALIFY must never disappear at the legacy IR boundary."""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

from _pietto_sql_emission_document import MYSQL_HINT
from _pietto_sql_mysql_case import mysql_lower
from pietto import cli


def _source(dialect: str, kind: str, predicate: str | None) -> str:
    source = f"""shape Row:
    id: Int
source rows: Row = {dialect}.table("rows")
{kind} ranked:
    from rows
    select:
        id
        rn = row_number() window(order by id)
"""
    if predicate is not None:
        source += f"    qualify:\n{predicate}\n"
    return source


PREDICATES = (
    "        rn <= 1",
    "        True",
    "        row_number() window(order by id) <= 1",
)
# The SQL of `_source(..., predicate)` for PostgreSQL; MySQL quotes with
# backticks. A window of the predicate is a hidden port of the derived table.
_QUALIFIED_SQL = {
    predicate: (
        'SELECT\n    "id",\n    "rn"\nFROM (\nSELECT\n    "id" AS "id",\n'
        f'    ROW_NUMBER() OVER (ORDER BY "id" ASC) AS "rn"{port}\n'
        f'FROM "rows"\n) AS "__pietto_qualify"\nWHERE\n    {where}'
    )
    for predicate, port, where in (
        (PREDICATES[0], "", '"rn" <= 1'),
        (PREDICATES[1], "", "TRUE"),
        (
            PREDICATES[2],
            ',\n    ROW_NUMBER() OVER (ORDER BY "id" ASC) AS "__pietto_qualify_0"',
            '"__pietto_qualify_0" <= 1',
        ),
    )
}


# A rank or bucket call with its OVER specification (one nesting level).
_RANK_CALL = re.compile(
    r"(?<![A-Z_])(?:ROW_NUMBER\(\)|DENSE_RANK\(\)|RANK\(\)|NTILE\(\d+\)) OVER "
    r'(?:\([^()]*(?:\([^()]*\)[^()]*)*\)|"[^"]*")'
)


def _quoted(sql: str, dialect: str) -> str:
    if dialect == "postgres":
        return sql
    # MySQL returns a rank or bucket as BIGINT UNSIGNED; it is cast to SIGNED.
    sql = _RANK_CALL.sub(r"CAST(\g<0> AS SIGNED)", sql).replace('"', "`")
    return sql.replace("SELECT", f"SELECT {MYSQL_HINT}", 1)


# Over a source without a shape a QUALIFY or ORDER BY name that is no selected
# output reads the input by name, through a private port as a typed input
# read does; `explain` and `emit-sql` lower it.
@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_qualify_over_a_source_without_a_shape_carries_its_input_reads(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str
) -> None:
    path = tmp_path / "main.pietto"
    path.write_text(
        f'source items = {dialect}.table("items")\n'
        "query q:\n    from items\n    select:\n        id\n        e = lower(email)\n"
        '    qualify:\n        items.price > 1 and e != "x" and price < id\n'
        "    order by price\n",
        encoding="utf-8",
    )
    assert cli.main(["explain", str(path)]) == 0
    capsys.readouterr()
    arguments = ["emit-sql", str(path), "--dialect", dialect, "--format", "json"]
    assert cli.main(arguments) == 0
    document = json.loads(capsys.readouterr().out)
    lower = 'lower("email")' if dialect == "postgres" else mysql_lower('"email"')
    assert document["artifacts"] == [
        {
            "kind": "relation",
            "name": "q",
            "sql": _quoted(
                'SELECT\n    "id",\n    "e"\nFROM (\nSELECT\n    "id" AS "id",\n'
                f'    {lower} AS "e",\n'
                '    "items"."price" AS "__pietto_qualify_0"\n'
                'FROM "items" AS "items"\n) AS "__pietto_qualify"\nWHERE\n'
                '    (("__pietto_qualify_0" > 1) AND ("e" <> \'x\''
                + (" COLLATE utf8mb4_0900_bin" if dialect == "mysql" else "")
                + ")) AND "
                '("__pietto_qualify_0" < "id")\n'
                "ORDER BY\n    "
                + ('"__pietto_qualify_0" IS NULL, ' if dialect == "mysql" else "")
                + '"__pietto_qualify_0" ASC',
                dialect,
            ),
        }
    ]
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-S2303"]


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
@pytest.mark.parametrize("output_format", ("text", "json"))
def test_public_emit_returns_complete_qualify_sql(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str, output_format: str
) -> None:
    source = _source(dialect, "query", PREDICATES[0])
    source += "query valid:\n    from rows\n    select:\n        id\n"
    path = tmp_path / "main.pietto"
    path.write_text(source, encoding="utf-8")
    arguments = ["emit-sql", str(path), "--dialect", dialect]
    if output_format == "json":
        arguments += ["--format", "json"]
    assert cli.main(arguments) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    sql = {
        "ranked": _quoted(_QUALIFIED_SQL[PREDICATES[0]], dialect),
        "valid": _quoted('SELECT\n    "id" AS "id"\nFROM "rows"', dialect),
    }
    if output_format == "json":
        document = json.loads(captured.out)
        assert document["ok"]
        assert document["artifacts"] == [
            {"kind": "relation", "name": name, "sql": text}
            for name, text in sql.items()
        ]
        assert document["diagnostics"] == []
    else:
        assert captured.out == "\n".join(
            f"-- {name}\n{text};\n" for name, text in sql.items()
        )


# The derived table groups by the computed key, so the QUALIFY and the ORDER BY
# outside it read the key whole and not its fields.
@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_qualify_and_its_order_by_read_a_computed_group_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], dialect: str
) -> None:
    path = tmp_path / "main.pietto"
    path.write_text(
        "shape Row:\n    id: Int\n    a: Int\n"
        f'source rows: Row = {dialect}.table("rows")\n'
        "query q:\n    from rows\n    let k = abs(a)\n    group by k\n"
        "    select:\n        k\n        v = abs(k)\n        c = count()\n"
        "    qualify rank() window(order by c) < 9 and k > 1\n"
        "    order by v, k desc\n",
        encoding="utf-8",
    )
    arguments = ["emit-sql", str(path), "--dialect", dialect, "--format", "json"]
    assert cli.main(arguments) == 0
    sql = json.loads(capsys.readouterr().out)["artifacts"][0]["sql"]
    inner, _, outer = sql.replace("`", '"').partition(') AS "__pietto_qualify"')
    _, _, group = inner.partition("GROUP BY\n")
    assert f'    {group.strip()} AS "__pietto_qualify_1"' in inner
    assert "__pietto_qualify_2" not in inner
    assert '"__pietto_qualify_1" > 1' in outer
    assert '"__pietto_qualify_1" DESC' in outer
    assert '"a"' not in outer
