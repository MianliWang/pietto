from __future__ import annotations

import contextlib
import io
import json

from pathlib import Path
from typing import Any

import pytest
from _pietto_cli_public import emit_sql
from _pietto_semantic_check import check

import pietto.cli as cli

SOURCE_PREFIX = (
    "shape Order:\n"
    "    region: Text\n"
    "    status: Text\n"
    "    customer_id: Text\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize(
    ("projection", "order_item"),
    [
        ("region", "region"),
        ("r = region", "r"),
        ("r = orders.region", "r"),
        ("total = count()", "total"),
        ("total = sum(amount)", "total"),
        ("average_score = avg(score)", "average_score"),
        ("unique_statuses = count_distinct(status)", "unique_statuses"),
        ("total = sum(amount + tax)", "total"),
        ("weighted = avg(score * weight)", "weighted"),
        ("normalized = count_distinct(lower(trim(status)))", "normalized"),
    ],
)
def test_grouped_order_accepts_supported_selected_outputs(
    projection: str,
    order_item: str,
) -> None:
    projections = (
        ("region", "total_orders = count()")
        if projection == "region"
        else ("region", projection, "total_orders = count()")
    )
    result = check(
        _grouped_relation(
            projections=projections,
            order_items=(f"{order_item} desc",),
        )
    )

    assert _errors(result) == []


@pytest.mark.parametrize("order_item", ["region", "region asc", "region desc"])
def test_grouped_order_accepts_existing_direction_syntax(order_item: str) -> None:
    result = check(
        _grouped_relation(
            projections=("region", "total_orders = count()"),
            order_items=(order_item,),
        )
    )

    assert _errors(result) == []


def test_grouped_order_preserves_duplicate_items_and_source_order_in_ast(
    tmp_path: Path,
) -> None:
    source = _grouped_relation(
        projections=("region", "total = count()"),
        order_items=("total desc", "region", "total asc"),
    )

    assert _errors(check(source)) == []
    result = emit_sql(tmp_path, source, "postgres")
    assert result.code == 0, result
    order = result.text.split("ORDER BY\n", 1)[1]
    assert [line.strip() for line in order.splitlines()] == [
        "COUNT(*) DESC,",
        '"region" ASC,',
        "COUNT(*) ASC;",
    ]


def test_grouped_satisfying_and_accepted_order_by_are_semantically_valid() -> None:
    result = check(
        _grouped_relation(
            projections=("region", "total = sum(amount + tax)"),
            satisfying="total > 1000",
            order_items=("total desc", "region asc"),
        )
    )

    assert _errors(result) == []


@pytest.mark.parametrize(
    "order_item",
    [
        "missing",
        "orders.region",
        "amount",
        "lower(region)",
        '"east"',
        "sum(amount)",
        "total + 1",
        "total > 1",
        'total > 1 and region == "east"',
    ],
)
def test_grouped_order_rejects_unsupported_item_shapes(order_item: str) -> None:
    result = check(
        _grouped_relation(
            projections=("region", "total = count()"),
            order_items=(order_item,),
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select output name",
        )
    ]


def test_grouped_order_ordinal_remains_parser_owned() -> None:
    result = check(
        _grouped_relation(
            projections=("region", "total = count()"),
            order_items=("1",),
        )
    )

    assert [diagnostic.code for diagnostic in result.diagnostics] == ["PIE-P1000"]


def test_grouped_order_rejects_original_name_for_renamed_group_key() -> None:
    result = check(
        _grouped_relation(
            projections=("r = region", "total = count()"),
            order_items=("region",),
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select output name",
        )
    ]


def test_grouped_order_preserves_duplicate_projection_primary_diagnostic() -> None:
    result = check(
        _grouped_relation(
            projections=("region", "region = count()"),
            order_items=("region",),
        )
    )

    assert _errors(result) == [
        ("PIE-S2305", "Duplicate projection field: region"),
    ]


def test_grouped_order_preserves_invalid_aggregate_primary_diagnostic() -> None:
    result = check(
        _grouped_relation(
            projections=("region", "bad_total = sum(status)"),
            order_items=("bad_total",),
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2314",
            "Aggregate function sum expects Int, Float, or Decimal field argument, "
            "got Text",
        ),
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select output name",
        ),
    ]


def test_grouped_order_rejects_unsupported_computed_projection_output() -> None:
    result = check(
        _grouped_relation(
            projections=("region", "doubled = amount + amount", "total = count()"),
            order_items=("doubled",),
        )
    )

    assert _errors(result) == [
        (
            "PIE-S2319",
            "Grouped scalar projection expressions are not supported yet; select the GROUP BY keys and aggregates by name here, then compute or add the column in another query that reads this one with `from` and has no `group by`",
        ),
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select output name",
        ),
    ]


def test_pietto_check_accepts_grouped_order_source(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "grouped-order.pietto",
        _grouped_relation(
            projections=("region", "total = sum(amount + tax)"),
            satisfying="total > 1000",
            order_items=("total desc", "region asc"),
        ),
    )

    assert cli.main(["check", str(path)]) == 0
    checked = capsys.readouterr()
    assert checked.out == f"OK: {path}\n"
    assert checked.err == ""


def _grouped_relation(
    *,
    projections: tuple[str, ...],
    order_items: tuple[str, ...],
    satisfying: str | None = None,
) -> str:
    projection_block = "".join(f"        {projection}\n" for projection in projections)
    satisfying_block = (
        "" if satisfying is None else f"    having:\n        {satisfying}\n"
    )
    order_block = "".join(f"        {item}\n" for item in order_items)
    return (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        region\n"
        "    select:\n"
        f"{projection_block}"
        f"{satisfying_block}"
        "    order by:\n"
        f"{order_block}"
    )


def _errors(result: Any) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _write(tmp_path: Path, name: str, text: str) -> Path:
    path = tmp_path / name
    path.write_text(text, encoding="utf-8")
    return path


@pytest.mark.parametrize("value", ["7", "-7", "True", '"text"'])
def test_grouped_standalone_constant_order_alias_keeps_positional_key_refusal(
    value: str,
) -> None:
    semantic = check(
        "shape Order:\n    region: Text\n    amount: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        + f"query q:\n    from orders\n    group by amount\n    select fixed = {value}, n = count()\n    order by fixed\n"
    )
    assert [d.code for d in semantic.diagnostics if d.severity == "error"] == [
        "PIE-S2380"
    ]


def test_an_order_by_of_an_output_its_aggregate_refuses_adds_no_error(
    tmp_path: Path,
) -> None:
    source = (
        "shape Line:\n    flag: Text\n    price: Decimal(12, 2)\n    discount: Decimal(12, 2)\n"
        'source lines: Line = postgres.table("lines")\n'
        "query q:\n    from lines\n    group by flag\n"
        "    select flag, revenue = sum(price * (1 - discount))\n"
        "    order by revenue desc\n"
    )
    (tmp_path / "main.pietto").write_text(source, encoding="utf-8")
    out = io.StringIO()
    with contextlib.chdir(tmp_path), contextlib.redirect_stdout(out):
        cli.main(["check", "main.pietto", "--format", "json"])
    found = json.loads(out.getvalue())["diagnostics"]
    # PIE-S2321 at `order by revenue` would only follow the PIE-S2315 at the sum.
    assert [(d["code"], d["location"]["line"]) for d in found] == [("PIE-S2315", 9)]
