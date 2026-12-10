"""Authored QUALIFY must never disappear at the legacy IR boundary."""

from __future__ import annotations

import json
import re
from pathlib import Path

import pytest

from pietto import cli
from pietto.parser_api import parse_source
from pietto.semantic import analyze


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
    return _RANK_CALL.sub(r"CAST(\g<0> AS SIGNED)", sql).replace('"', "`")


def _grouped_qualify(dialect: str, predicate: str, *, context: str = "grouped") -> str:
    """Line 19, column 9 holds ``predicate``."""

    body = {
        "grouped": """    group by cat
    select:
        cat
        total = sum(price)
        rk = rank() window(order by cat desc)
""",
        "rows": """    select:
        id
        c = cat
        n = price
        rk = rank() window(order by cat desc)
""",
        # Aggregates without GROUP BY: one group without keys.
        "aggregated": """    select:
        total = sum(price)
        n = count()
        low = min(price)
        high = max(price)
""",
    }[context]
    return f"""shape Row:
    id: Int
    cat: Text
    price: Int
source items: Row = {dialect}.table("items")
query g:
    from items
    let p = price
    let pp = price * 2
    let k = cat
    let has = any(o.price > items.price for o in items)
    let hk = any(o.cat == items.cat for o in items)
{body}    qualify:
        {predicate}
"""


def test_grouped_qualify_walks_each_shared_let_value_once(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    from pietto.semantic import expressions

    # Each let names the one before it twice: a walk along every path would
    # take 2**40 steps, a walk of each let value once takes some hundreds.
    depth = 40
    lets = "    let a0 = 1\n" + "".join(
        f"    let a{i} = a{i - 1} + a{i - 1}\n" for i in range(1, depth + 1)
    )
    source = _grouped_qualify("postgres", "rk <= 2").replace(
        "    let p = price\n", lets + "    let p = price\n", 1
    )
    parsed = parse_source(source, path="main.pietto")
    assert parsed.ast is not None and not parsed.diagnostics
    original = expressions._captured_field_children
    calls = 0

    def counted(expression):
        nonlocal calls
        calls += 1
        assert calls <= 20 * depth, "QUALIFY walked a shared let value again"
        return original(expression)

    monkeypatch.setattr(expressions, "_captured_field_children", counted)
    assert analyze(parsed.ast).diagnostics == ()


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
    assert document["artifacts"] == [
        {
            "kind": "relation",
            "name": "q",
            "sql": _quoted(
                'SELECT\n    "id",\n    "e"\nFROM (\nSELECT\n    "id" AS "id",\n'
                f"    {'lower' if dialect == 'postgres' else 'LOWER'}"
                '("email") AS "e",\n'
                '    "items"."price" AS "__pietto_qualify_0"\n'
                'FROM "items" AS "items"\n) AS "__pietto_qualify"\nWHERE\n'
                '    (("__pietto_qualify_0" > 1) AND ("e" <> \'x\')) AND '
                '("__pietto_qualify_0" < "id")\n'
                'ORDER BY\n    "__pietto_qualify_0" ASC',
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
