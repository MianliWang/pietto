"""PostgreSQL scalar expression SQL through the public single-file CLI.

The capability tables name these tests as the evidence of each rendering
(`tests/test_sql_postgres_expressions.py`), so each keeps its name and asserts
the emitted `SELECT` items of `pietto emit-sql FILE --dialect postgres`.
"""

from __future__ import annotations

import contextlib
import io
import json
import re
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_emission as probe
from _pietto_semantic_expressions import emitted_sql
from pietto import cli

HEADER = """shape Row:
    id: Int
    email: Text
    code: Text | None
    width: Int
    count: Int
    age: Int
    active: Bool
    done: Bool
    deleted_at: Timestamp | None
    amount: Decimal(9, 2) | None
    ratio: Float | None
    opened_on: Date | None
    opened_at: Timestamp | None
    due: Date
source rows: Row = postgres.table("rows")
query q:
    from rows
"""


def _emit(
    tmp_path: Path, *items: str, where: str | None = None
) -> tuple[int, str, str]:
    source = HEADER + (f"    where {where}\n" if where else "") + "    select:\n"
    source += "".join(f"        {item}\n" for item in items)
    path = tmp_path / "expressions.pietto"
    path.write_text(source, encoding="utf-8")
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = cli.main(["emit-sql", str(path), "--dialect", "postgres"])
    return code, out.getvalue(), err.getvalue()


def _selected(tmp_path: Path, *items: str, where: str | None = None) -> list[str]:
    """The SELECT list's rendered items, without their aliases."""
    code, out, err = _emit(tmp_path, *items, where=where)
    assert (code, err) == (0, ""), err
    lines = out.splitlines()
    start = lines.index("SELECT") + 1
    end = next(i for i, line in enumerate(lines) if line.startswith("FROM "))
    rendered = [line.strip().removesuffix(",") for line in lines[start:end]]
    names = [item.split(" = ", 1)[0] for item in items]
    for line, name in zip(rendered, names, strict=True):
        assert line.endswith(f' AS "{name}"'), line
    return [
        line.removesuffix(f' AS "{name}"')
        for line, name in zip(rendered, names, strict=True)
    ]


def _where(tmp_path: Path, condition: str) -> str:
    code, out, err = _emit(tmp_path, "id", where=condition)
    assert (code, err) == (0, ""), err
    (line,) = [line for line in out.splitlines() if line.startswith("WHERE ")]
    return line.removeprefix("WHERE ").removesuffix(";")


def test_lower_and_trim_calls_render_recursively(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = lower(trim(email))") == ['lower(trim("email"))']


def test_concat_uses_the_null_propagating_postgres_operator(tmp_path: Path) -> None:
    # PostgreSQL concat() skips NULL arguments; Pietto concat is NULL then.
    assert _selected(
        tmp_path, 'a = concat(code, "-")', 'b = concat("雪", lower(email), code)'
    ) == ["(\"code\" || '-')", '(\'雪\' || lower("email") || "code")']


def test_lpad_never_truncates_and_add_months_clamps(tmp_path: Path) -> None:
    # PostgreSQL lpad() truncates a longer text; Pietto's lpad keeps it, and a
    # date plus months is clamped to the end of a shorter month. PostgreSQL's
    # dates go past 9999-12-31 and before 1000-01-01; Pietto's fail there.
    assert _selected(
        tmp_path, 'a = lpad(email, width, "0")', "b = add_months(due, 1)"
    ) == [
        'CASE WHEN length("email") >= "width" THEN "email" '
        'ELSE lpad("email", CAST("width" AS integer), \'0\') END',
        "(CAST(NULLIF(COALESCE(NULLIF(NULLIF(GREATEST(LEAST(COALESCE("
        '"due" + make_interval(years => 8000, months => CASE WHEN 1 NOT BETWEEN '
        "-108000 AND 108000 THEN 1200000 ELSE CAST(1 AS integer) END), "
        "TIMESTAMP '9000-01-01 12:00:00'), TIMESTAMP '18000-01-01'), "
        "TIMESTAMP '8999-12-31'), TIMESTAMP '18000-01-01'), "
        "TIMESTAMP '8999-12-31'), CAST((SELECT 'Pietto Date out of range: the "
        "result is outside 1000-01-01 to 9999-12-31; filter the rows first') || '' "
        "AS timestamp)), TIMESTAMP '9000-01-01 12:00:00') AS date) - 2921940)",
    ]


def test_nested_add_months_render_their_date_once(tmp_path: Path) -> None:
    # Each one rendered its date twice, so 40 of them took 2**40 renderings.
    item = "b = " + "add_months(" * 40 + "due" + ", 1)" * 40
    (rendered,) = _selected(tmp_path, item)
    assert rendered.count("make_interval(") == 40
    assert rendered.count('"due"') == 1


@pytest.mark.parametrize(
    ("key", "shift"),
    (
        ("add_months(due, 1)", "add_months(x, 1)"),
        ("add_months(due, 1)", "add_months(x, n)"),
        ("add_months(due, 1)", "year(add_months(x, 11))"),
        ('add_months(date_trunc("month", due), 1)', "add_months(x, -1)"),
    ),
)
def test_a_shifted_group_key_keeps_its_text_when_it_is_shifted_again(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], key: str, shift: str
) -> None:
    # PostgreSQL finds a group key in a selected value by its whole text. A
    # guard that wrote the key again without the key's own guard read "due"
    # outside GROUP BY: SQLSTATE 42803.
    path = tmp_path / "grouped.pietto"
    path.write_text(
        f"{HEADER}    let x = {key}\n    let n = width\n    group by x, n\n"
        f"    select x, n, y = {shift}, c = count()\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "postgres"]) == 0
    selected, keys = capsys.readouterr().out.split("\nGROUP BY\n")
    group = keys.splitlines()[0].strip().removesuffix(",")
    assert group.count('"due"') == 1
    assert selected.count(group) == selected.count('"due"') == 2


def test_len_call_uses_postgres_length(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = len(email)") == ['CAST(length("email") AS bigint)']


def test_matches_call_uses_postgres_regex_operator(tmp_path: Path) -> None:
    assert _where(tmp_path, 'matches(email, ".+@.+")') == "\"email\" ~ '.+@.+'"


def test_q1_cast_and_qualified_field_traversal_render(tmp_path: Path) -> None:
    assert _selected(tmp_path, "a = Float(id)") == ['CAST("id" AS double precision)']


def test_text_cast_and_scalar_function_sql_shapes(tmp_path: Path) -> None:
    assert _selected(
        tmp_path,
        "a = round(amount, 2)",
        "b = round(ratio)",
        'c = date_trunc("month", opened_on)',
        'd = date_trunc("minute", opened_at)',
        "e = Text(id)",
    ) == [
        'CAST(round("amount", 2) AS pg_catalog.numeric(9, 2))',
        'CASE WHEN abs(("ratio" - trunc("ratio"))) >= 0.5 THEN trunc("ratio") '
        '+ CASE WHEN "ratio" < 0 THEN -1.0 ELSE 1.0 END ELSE trunc("ratio") END',
        "CAST(date_trunc('month', CAST(\"opened_on\" AS timestamp)) AS date)",
        "date_trunc('minute', \"opened_at\")",
        'CAST("id" AS text)',
    ]


@pytest.mark.parametrize(
    ("operator", "expected"),
    [
        ("==", '"count" = 1'),
        ("!=", '"count" <> 1'),
        ("<", '"count" < 1'),
        ("<=", '"count" <= 1'),
        (">", '"count" > 1'),
        (">=", '"count" >= 1'),
    ],
)
def test_comparison_ir_maps_supported_operators(
    tmp_path: Path, operator: str, expected: str
) -> None:
    assert _selected(tmp_path, f"a = count {operator} 1") == [expected]


@pytest.mark.parametrize(
    ("condition", "expected"),
    [
        ("deleted_at is None", '"deleted_at" IS NULL'),
        ("deleted_at is not None", '"deleted_at" IS NOT NULL'),
    ],
)
def test_is_null_ir_renders_both_forms(
    tmp_path: Path, condition: str, expected: str
) -> None:
    assert _where(tmp_path, condition) == expected


def test_between_ir_renders_inclusive_predicate(tmp_path: Path) -> None:
    assert _where(tmp_path, "18 <= age <= 65") == '"age" BETWEEN 18 AND 65'


@pytest.mark.parametrize(
    ("operator", "expected"), [("+", '+"count"'), ("-", '-CAST("count" AS bigint)')]
)
def test_unary_ir_renders_supported_operators(
    tmp_path: Path, operator: str, expected: str
) -> None:
    assert _selected(tmp_path, f"a = {operator}count") == [expected]


@pytest.mark.parametrize(
    ("expression", "expected"),
    [
        ("count + 2", 'CAST("count" AS bigint) + 2'),
        ("count - 2", 'CAST("count" AS bigint) - 2'),
        ("count * 2", 'CAST("count" AS bigint) * 2'),
        ("Float(count) / 2.0", '(CAST("count" AS double precision)) / 2.0'),
        ("count % 2", 'CAST("count" AS bigint) % 2'),
        ("active and done", '"active" AND "done"'),
        ("active or done", '"active" OR "done"'),
    ],
)
def test_binary_ir_renders_supported_operators(
    tmp_path: Path, expression: str, expected: str
) -> None:
    assert _selected(tmp_path, f"a = {expression}") == [expected]


def test_int_arithmetic_widens_before_each_narrow_operation() -> None:
    sql = emitted_sql(
        HEADER.replace("count: Int", "count: Int | None\n    pk = unique(id)")
        + """    select:
        count
        shift = (count + 1) * 2
        opposite = -coalesce(count, 0)
        magnitude = abs(nullif(count, 0))
        product = (count if active else age) * width
        quotient = count / (-1)
        zero = count % 0
        other = 1 + count
        empty = count + None
        previous = lag(count) window(order by id)
        high = 2147483647
        precise = abs(amount)
        approximate = -ratio
query later:
    from q
    select:
        first = high + 1
        second = previous - 1
query matched:
    from rows
    select seen = any(other.id + 1 == rows.id for other in rows)
query extremes:
    from rows
    select:
        lo = min(count)
        hi = max(count)
        bumped = max(count) + 1
        opposite = -min(count)
        earliest = first(count, order by id)
        latest = last(count, order by id)
        later = first(count, order by id) + 1
        negative = -last(count, order by id)
        magnitude = abs(nullif(first(count, order by id), None))
"""
    )
    assert sql["q"] == (
        "SELECT\n"
        '    "count" AS "count",\n'
        '    (CAST("count" AS bigint) + 1) * 2 AS "shift",\n'
        '    -CAST(COALESCE("count", 0) AS bigint) AS "opposite",\n'
        '    abs(CAST(NULLIF("count", 0) AS bigint)) AS "magnitude",\n'
        '    CAST(CASE WHEN "active" THEN "count" ELSE "age" END AS bigint) * "width" AS "product",\n'
        '    CAST("count" AS bigint) / (-1) AS "quotient",\n'
        '    CAST("count" AS bigint) % 0 AS "zero",\n'
        '    CAST(1 AS bigint) + "count" AS "other",\n'
        '    "count" + CAST(NULL AS bigint) AS "empty",\n'
        '    LAG("count") OVER (ORDER BY "id" ASC) AS "previous",\n'
        '    2147483647 AS "high",\n'
        '    abs("amount") AS "precise",\n'
        '    -"ratio" AS "approximate"\n'
        'FROM "rows"'
    )
    assert sql["later"].endswith(
        "SELECT\n"
        '    CAST("high" AS bigint) + 1 AS "first",\n'
        '    CAST("previous" AS bigint) - 1 AS "second"\n'
        'FROM "q"'
    )
    assert (
        'WHERE (CAST("_pietto_value_1"."id" AS bigint) + 1) = "rows"."id"'
        in sql["matched"]
    )
    assert sql["extremes"] == (
        "SELECT\n"
        '    MIN("count") AS "lo",\n'
        '    MAX("count") AS "hi",\n'
        '    CAST(MAX("count") AS bigint) + 1 AS "bumped",\n'
        '    -CAST(MIN("count") AS bigint) AS "opposite",\n'
        '    (ARRAY_AGG("count" ORDER BY "id" ASC))[1] AS "earliest",\n'
        '    (ARRAY_AGG("count" ORDER BY "id" DESC))[1] AS "latest",\n'
        '    CAST((ARRAY_AGG("count" ORDER BY "id" ASC))[1] AS bigint) + 1 AS "later",\n'
        '    -CAST((ARRAY_AGG("count" ORDER BY "id" DESC))[1] AS bigint) AS "negative",\n'
        '    abs(CAST(NULLIF((ARRAY_AGG("count" ORDER BY "id" ASC))[1], NULL) AS bigint)) AS "magnitude"\n'
        'FROM "rows"'
    )


def test_postgres_distinct_precedes_order_and_limit() -> None:
    source = (
        HEADER.replace("id: Int", "id: Int | None")
        + "    where active\n"
        + "    select rows.id, size = width\n"
        + "    order by size desc, rows.id\n"
        + "    limit 2\n"
    )
    ordinary = emitted_sql(source)["q"]
    distinct = emitted_sql(source.replace("select ", "select distinct "))["q"]
    assert ordinary.startswith("SELECT\n")
    assert distinct == ordinary.replace("SELECT\n", "SELECT DISTINCT\n", 1)
    assert (
        distinct.index("WHERE ")
        < distinct.index("ORDER BY")
        < distinct.index("LIMIT 2")
    )


def test_a_char_column_is_read_as_text_without_its_padding(tmp_path: Path) -> None:
    """PostgreSQL's `char(n)` ignores trailing spaces in `=` and pads its results; `varchar` and
    `text` do neither, and an index on such a column serves the comparison as it is written."""
    body = (
        "    from rows\n"
        '    where code == "ab" and code like "a%"\n'
        "    select:\n        code\n        n = len(code)\n"
    )

    def sql(name: str, **storage: Any) -> str:
        _, data = probe.temporal_case(
            tmp_path / name,
            "postgres",
            body,
            fields=(("id", "Int", False), ("code", "Text", False)),
            representations={"code": probe.text_column(**storage)},
        )
        document = json.loads(data)
        assert document["status"] == "VERIFIED", document
        return document["sql"]

    text = sql("text", kind="pg_text")
    assert sql("varchar", kind="pg_varchar", length=8) == text
    assert sql("unbounded", kind="pg_varchar", length=None) == text
    char = sql("char", kind="pg_char", length=8)
    assert char.count('"code"') == text.count('"code"')
    assert "CAST(" + '"s0"."code"' + " AS pg_catalog.text)" in char
    assert char == re.sub(r'("\w+"\."code")', r"CAST(\1 AS pg_catalog.text)", text)
