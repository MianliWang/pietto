from __future__ import annotations

import json
from pathlib import Path
from typing import Any, cast

import pytest
from _pietto_cli_public import emit_sql
from _pietto_semantic_check import check, projections

import pietto.cli as cli

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    region: Text | None\n"
    "    customer_id: Text\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    price: Decimal\n"
    'source orders: Order = postgres.table("orders")\n'
)


def test_grouped_semantic_schema_for_bare_key_and_aggregates() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
        "        revenue = sum(amount)\n"
        "        average_score = avg(score)\n"
    )

    result = check(source)

    assert _errors(result) == []
    assert list(_schema(source)) == ["status", "total", "revenue", "average_score"]
    _assert_field(source, "status", "Text", "non_null")
    _assert_field(source, "total", "Int", "non_null")
    _assert_field(source, "revenue", "Int", "non_null")
    _assert_field(source, "average_score", "Float", "nullable")


def test_grouped_semantic_schema_for_qualified_key_and_alias() -> None:
    source = (
        SOURCE_PREFIX + "query grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        orders.region\n"
        "    select:\n"
        "        bucket = orders.region\n"
        "        score_total = sum(score)\n"
    )

    result = check(source)

    assert _errors(result) == []
    assert list(_schema(source)) == ["bucket", "score_total"]
    _assert_field(source, "bucket", "Text", "nullable")
    _assert_field(source, "score_total", "Float", "non_null")


def test_equivalent_bare_and_qualified_group_keys_diagnose_later_duplicate() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "        orders.status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
    )

    result = check(source)

    assert _errors(result) == [
        ("PIE-S2317", "Duplicate GROUP BY key: orders.status"),
    ]


def test_unknown_group_key_suppresses_dependent_projection_cascade() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        missing\n"
        "    select:\n"
        "        missing\n"
        "        total = count()\n"
    )

    result = check(source)

    assert _errors(result) == [
        ("PIE-S2102", "Unknown field: missing"),
    ]
    assert "PIE-S2318" not in _error_codes(result)


def test_non_grouped_plain_projection_is_rejected_with_unknown_schema_field() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        customer_id\n"
        "        total = count()\n"
    )

    result = check(source)

    assert _errors(result) == [
        (
            "PIE-S2318",
            "Grouped projection is not a GROUP BY key: customer_id; add customer_id to `group by`",
        ),
    ]


@pytest.mark.parametrize(
    ("field", "hint"),
    [
        # `max` takes a number, a Date or a Timestamp: the hint names it only then.
        (
            "amount",
            "add amount to `group by`, or select an aggregate of it, such as `max(amount)`",
        ),
        (
            "price",
            "add price to `group by`, or select an aggregate of it, such as `max(price)`",
        ),
        ("customer_id", "add customer_id to `group by`"),
        ("region", "add region to `group by`"),
    ],
)
def test_non_grouped_field_hint_names_max_only_for_a_type_max_takes(
    field: str, hint: str
) -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        f"        {field}\n"
        "        total = count()\n"
    )

    assert _errors(check(source)) == [
        ("PIE-S2318", f"Grouped projection is not a GROUP BY key: {field}; {hint}")
    ]


def test_scalar_group_key_expression_projection_keeps_its_checked_type() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        label = lower(status)\n"
        "        total = count()\n"
    )

    result = check(source)

    assert _errors(result) == []
    _assert_field(source, "label", "Text", "non_null")
    _assert_field(source, "total", "Int", "non_null")


def test_unaliased_grouped_aggregate_projection_is_rejected_and_suppressed() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        count()\n"
    )

    result = check(source)

    assert _errors(result) == [
        ("PIE-S2313", "Aggregate count() projection requires an explicit alias"),
    ]


def test_pure_grouping_without_aggregate_is_deferred_but_schema_is_known() -> None:
    source = (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
    )

    result = check(source)

    assert _errors(result) == [
        ("PIE-S2320", "Grouped output without an aggregate is not supported yet"),
    ]


@pytest.mark.parametrize("order_item", ["sum(amount) desc", "orders.status"])
def test_unsupported_grouped_order_by_items_emit_s2321(order_item: str) -> None:
    result = check(
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
        "    order by:\n"
        f"        {order_item}\n"
    )

    assert _errors(result) == [
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select output name",
        ),
    ]


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    select:\n        kind\n        name\n        n = count()\n",
            (
                "PIE-S2318",
                "Grouped projection is not a GROUP BY key: name; add name to `group by`",
                7,
                9,
            ),
        ),
        (
            "    select:\n        kind\n        u = lower(name)\n        n = count()\n",
            (
                "PIE-S2318",
                "Grouped projection is not a GROUP BY key: name; add name to `group by`",
                7,
                19,
            ),
        ),
        (
            "    select:\n        kind\n",
            (
                "PIE-S2320",
                "Grouped output without an aggregate is not supported yet",
                4,
                5,
            ),
        ),
        (
            "    select:\n        kind\n        m = min(x + 1)\n",
            (
                "PIE-S2315",
                "Aggregate function min requires a direct field argument; "
                "expression arguments are not supported yet",
                7,
                13,
            ),
        ),
    ],
)
def test_grouped_relation_over_a_source_without_a_shape_checks_by_field_name(
    body: str,
    expected: tuple[str, str, int, int],
) -> None:
    result = check(
        'source items = postgres.table("shop.items")\n'
        "query q:\n"
        "    from items\n"
        "    group by kind\n" + body
    )

    # Before: no grouping rule was checked over a row of unknown type, and SQL
    # dropped GROUP BY (`select: kind` emitted every row) or every aggregate.
    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [expected]


@pytest.mark.parametrize("key", ["n", "name", "kind desc"])
def test_grouped_order_by_over_a_source_without_a_shape_is_refused_whole(
    key: str,
) -> None:
    result = check(
        'source items = postgres.table("shop.items")\n'
        "query q:\n"
        "    from items\n"
        "    group by kind\n"
        "    select:\n        kind\n        n = count()\n"
        f"    order by {key}\n"
    )

    # As before, whatever the key: emission does not take such a relation.
    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [
        (
            "PIE-S2321",
            "Unsupported grouped ORDER BY item; expected a supported select "
            "output name",
            8,
            5,
        )
    ]


def test_duplicate_group_key_over_a_source_without_a_shape_is_refused() -> None:
    result = check(
        'source items = postgres.table("shop.items")\n'
        "query q:\n"
        "    from items\n"
        "    group by:\n"
        "        kind\n"
        "        items.kind\n"
        "    select:\n"
        "        kind\n"
        "        n = count()\n"
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.location.line,
            diagnostic.location.column,
        )
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ] == [("PIE-S2317", "Duplicate GROUP BY key: items.kind", 6, 9)]


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        (
            "revenue = sum(status)",
            (
                "PIE-S2314",
                "Aggregate function sum expects Int, Float, Decimal, or Duration field "
                "argument, got Text",
            ),
        ),
        (
            "revenue = sum(1)",
            (
                "PIE-S2315",
                "Aggregate function sum takes a field, fields and number literals joined by `+`, `-` and `*`, `Float(...)` of these, or a conditional of these, of an Int, Float, Decimal or Duration type; select the expression under a name in one query and `sum` that name in another that reads it with `from`",
            ),
        ),
        (
            "revenue = sum(avg(amount))",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            "revenue = sum(amount) if any(o.amount > 0 for o in orders) else 1",
            (
                "PIE-S2310",
                "An output that computes over sum() cannot hold `any(...)` over a relation; select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
    ],
)
def test_grouped_aggregate_invalid_shapes_match_phase20_behavior(
    projection: str,
    expected: tuple[str, str],
) -> None:
    result = check(
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        f"        {projection}\n"
    )

    assert _errors(result) == [expected]


def test_cli_check_succeeds_for_valid_grouped_relation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "grouped.pietto", _valid_grouped_source())

    assert cli.main(["check", str(path)]) == 0

    captured = capsys.readouterr()
    assert captured.out == f"OK: {path}\n"
    assert captured.err == ""


def test_emit_sql_json_succeeds_for_valid_grouped_relation(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(tmp_path, "grouped.pietto", _valid_grouped_source())

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 0
    )

    result = _read_json(capsys)
    assert result["ok"] is True
    assert result["diagnostics"] == []
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    assert diagnostics == []
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert len(artifacts) == 1
    assert artifacts[0]["name"] == "grouped_orders"
    assert "GROUP BY" in cast(str, artifacts[0]["sql"])


def test_downstream_relation_from_grouped_relation_emits_by_relation_name(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = _write(
        tmp_path,
        "downstream-grouped.pietto",
        _valid_grouped_source() + "query downstream:\n"
        "    from grouped_orders\n"
        "    select:\n"
        "        status\n"
        "        total\n",
    )

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 0
    )

    result = _read_json(capsys)
    assert result["ok"] is True
    assert result["diagnostics"] == []
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert [artifact["name"] for artifact in artifacts] == [
        "grouped_orders",
        "downstream",
    ]
    assert 'FROM "grouped_orders"' in cast(str, artifacts[1]["sql"])


def _valid_grouped_source() -> str:
    return (
        SOURCE_PREFIX + "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
    )


def _errors(result: Any) -> list[tuple[str, str]]:
    return [
        (diagnostic.code, diagnostic.message)
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


def _error_codes(result: Any) -> list[str]:
    return [code for code, _message in _errors(result)]


def _schema(source: str) -> dict[str, tuple[str, str]]:
    """The last relation's select items' (type, nullability), from `explain`."""
    items = list(projections(source).values())[-1]
    return {
        name: (item.type.name, item.type.nullability) for name, item in items.items()
    }


def _assert_field(
    source: str, name: str, expected_type: str, expected_nullability: str
) -> None:
    assert _schema(source)[name] == (expected_type, expected_nullability)


def _write(tmp_path: Path, name: str, source: str) -> Path:
    path = tmp_path / name
    path.write_text(source, encoding="utf-8")
    return path


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    return cast(dict[str, object], json.loads(captured.out))


@pytest.mark.parametrize("use_let", [False, True])
def test_join_group_keys_keep_self_join_occurrences_distinct(
    tmp_path: Path, use_let: bool, capsys: pytest.CaptureFixture[str]
) -> None:
    source = (
        SOURCE_PREFIX + "query grouped_orders:\n"
        "    from orders\n"
        "    let peer = orders\n"
        "    cross join peer\n"
        + ("    let peer_key = peer.status\n" if use_let else "")
        + "    group by:\n"
        "        orders.status\n"
        + ("        peer_key\n" if use_let else "        peer.status\n")
        + "    select:\n"
        "        original_status = orders.status\n"
        "        peer_status = peer.status\n"
        "        total = count()\n"
        "    order by:\n"
        "        peer_status\n"
    )
    result = check(source)

    assert result.diagnostics == ()
    path = _write(tmp_path, "peers.pietto", source)
    assert cli.main(["explain", str(path), "--format", "json"]) == 0
    (relation,) = json.loads(capsys.readouterr().out)["metadata"]["relations"]
    keys = relation["query"]["group_keys"]
    assert [(k["input"], k["relation"], k["field"]) for k in keys] == [
        (0, "orders", "status"),
        (1, "orders", "status"),
    ]
    emitted = emit_sql(tmp_path, source, "postgres")
    assert emitted.code == 0, emitted
    assert (
        'GROUP BY\n    "orders"."status",\n    "peer"."status"\nORDER BY\n'
        '    "peer"."status" ASC;\n'
    ) in emitted.text


def test_join_group_key_bare_and_qualified_reads_share_one_identity() -> None:
    result = check(
        SOURCE_PREFIX + "shape Label:\n"
        "    label: Text\n"
        'source labels: Label = postgres.table("labels")\n'
        "query grouped_orders:\n"
        "    from orders\n"
        "    let peer = labels\n"
        "    cross join peer\n"
        "    group by:\n"
        "        label\n"
        "        peer.label\n"
        "    select:\n"
        "        label\n"
        "        total = count()\n"
    )

    assert _errors(result) == [("PIE-S2317", "Duplicate GROUP BY key: peer.label")]
    diagnostic = result.diagnostics[0]
    # At the later key, `peer.label`.
    assert (diagnostic.location.line, diagnostic.location.column) == (18, 9)
