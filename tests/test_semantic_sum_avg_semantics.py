from __future__ import annotations

from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli

NULLABLE_FLOAT = ("Float", "nullable")

SOURCE_PREFIX = (
    "shape Order:\n"
    "    status: Text\n"
    "    amount: Int\n"
    "    score: Float\n"
    "    price: Decimal\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("relation_kind", ["table", "query"])
def test_direct_aliased_sum_avg_projections_are_semantically_accepted(
    tmp_path: Path, relation_kind: str
) -> None:
    relation = _relation(
        tmp_path,
        SOURCE_PREFIX + f"{relation_kind} paid_order_stats:\n"
        "    from orders\n"
        '    where status == "paid"\n'
        "    select:\n"
        "        total = count()\n"
        "        revenue = sum(amount)\n"
        "        score_total = sum(score)\n"
        "        average_amount = avg(amount)\n"
        "        average_score = avg(score)\n",
    )

    assert list(_fields(relation).items()) == [
        ("total", ("Int", "non_null")),
        ("revenue", ("Int", "nullable")),
        ("score_total", NULLABLE_FLOAT),
        ("average_amount", NULLABLE_FLOAT),
        ("average_score", NULLABLE_FLOAT),
    ]
    assert {
        item["name"]: (item["type"]["canonical_name"], item["type"]["nullability"])
        for item in relation["projections"]
    } == _fields(relation)


def test_qualified_sum_avg_field_arguments_are_semantically_accepted(
    tmp_path: Path,
) -> None:
    relation = _relation(
        tmp_path,
        SOURCE_PREFIX + "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        revenue = sum(orders.amount)\n"
        "        average = avg(orders.score)\n",
    )

    assert _fields(relation) == {
        "revenue": ("Int", "nullable"),
        "average": NULLABLE_FLOAT,
    }


@pytest.mark.parametrize(
    ("source", "expected"),
    [
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    where sum(amount) > 0\n"
            "    select:\n"
            "        total = count()\n",
            (
                "PIE-S2308",
                "Aggregate sum() is not allowed in where clause; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            "shape Order:\n"
            "    amount: Int\n"
            "    positive_average = check(avg(amount) > 0)\n",
            (
                "PIE-S2308",
                "Aggregate avg() is not allowed in shape check; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            "derive total(amount: Int) -> Int:\n    return sum(amount)\n",
            (
                "PIE-S2308",
                "Aggregate sum() is not allowed in derive body; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            "shape Order:\n    amount: Int\n    total: Int derive avg(amount)\n",
            (
                "PIE-S2308",
                "Aggregate avg() is not allowed in field derive body; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        total = count()\n"
            "    order by:\n"
            "        sum(amount)\n",
            (
                "PIE-S2308",
                "Aggregate sum() is not allowed in order by; "
                "use it only as a direct aliased select projection",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        revenue = sum()\n",
            (
                "PIE-S2309",
                "Aggregate function sum expects 1 arguments, got 0",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        average = avg(amount, score)\n",
            (
                "PIE-S2309",
                "Aggregate function avg expects 1 arguments, got 2",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        revenue = sum(status)\n",
            (
                "PIE-S2314",
                "Aggregate function sum expects Int, Float, or Decimal field "
                "argument, got Text",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        average = avg(status)\n",
            (
                "PIE-S2314",
                "Aggregate function avg expects Int, Float, or Decimal field "
                "argument, got Text",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        average = avg(1)\n",
            (
                "PIE-S2315",
                "Aggregate function avg requires a direct field argument; "
                "expression arguments are not supported yet",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        revenue = sum(avg(amount))\n",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        revenue = sum(lower(avg(amount)))\n",
            ("PIE-S2311", "Nested aggregate avg() is not supported"),
        ),
        (
            SOURCE_PREFIX
            + "table paid_order_stats:\n    from orders\n    select:\n        revenue = sum(amount) if True else 1\n",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around sum(); select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        avg(amount)\n",
            (
                "PIE-S2313",
                "Aggregate avg() projection requires an explicit alias",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        status\n"
            "        revenue = sum(amount)\n",
            (
                "PIE-S2312",
                "Aggregate projections cannot be mixed with non-aggregate "
                "projections without GROUP BY",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        mean_amount = mean(amount)\n",
            (
                "PIE-S2103",
                "Unknown function: mean; the available aggregates are avg, "
                "count, count_distinct, first, last, max, median, min, pstdev, "
                "pvariance, quantile, stddev, string_agg, sum and variance",
            ),
        ),
    ],
)
def test_sum_avg_aggregate_diagnostics(
    tmp_path: Path, source: str, expected: tuple[str, str]
) -> None:
    assert _errors(tmp_path, source) == [expected]


@pytest.mark.parametrize(
    "projection",
    [
        "revenue = sum(status)",
        "revenue = sum(1)",
        "revenue = sum(avg(amount))",
    ],
)
def test_invalid_sum_avg_projection_aliases_keep_unknown_schema(
    tmp_path: Path, projection: str
) -> None:
    source = (
        SOURCE_PREFIX + "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(tmp_path, source)
    assert _metadata(tmp_path, source) is None


def test_mixed_sum_projection_does_not_publish_precise_sum_schema(
    tmp_path: Path,
) -> None:
    source = (
        SOURCE_PREFIX + "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        status\n"
        "        revenue = sum(amount)\n"
    )

    assert [code for code, _ in _errors(tmp_path, source)] == ["PIE-S2312"]
    assert _metadata(tmp_path, source) is None


def test_round_of_an_avg_names_the_two_query_route_that_is_accepted(
    tmp_path: Path,
) -> None:
    grouped = (
        SOURCE_PREFIX + "query per_status:\n    from orders\n    group by status\n"
    )
    composed = grouped + "    select status, mean = round(avg(price), 2)\n"
    assert cli.check(tmp_path, composed).json["diagnostics"] == []
    accepted = (
        grouped + "    select status, mean = avg(price)\n"
        "query rounded:\n"
        "    from per_status\n"
        "    select status, mean = round(mean, 2)\n"
    )
    assert cli.check(tmp_path, accepted).json["diagnostics"] == []


@pytest.mark.parametrize(
    ("projection", "expected"),
    [
        ("revenue = sum(missing)", ("PIE-S2102", "Unknown field: missing")),
        (
            "average = avg(payments.amount)",
            ("PIE-S2102", "Unknown field: payments.amount"),
        ),
    ],
)
def test_sum_avg_unknown_field_suppresses_aggregate_cascade(
    tmp_path: Path, projection: str, expected: tuple[str, str]
) -> None:
    source = (
        SOURCE_PREFIX + "table paid_order_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"        {projection}\n"
    )

    assert _errors(tmp_path, source) == [expected]


# The sample deviation and the sample and population variances and deviation
# share one argument and result rule.
SPREADS = ("stddev", "variance", "pvariance", "pstdev")


@pytest.mark.parametrize("function", SPREADS)
def test_stddev_of_an_int_or_float_field_is_a_nullable_float(
    tmp_path: Path, function: str
) -> None:
    """`stddev` is the sample deviation of an Int or Float direct field, an
    alias of either or a qualified field; below two values it is None.
    `variance`, `pvariance` and `pstdev` take the same arguments."""
    source = (
        SOURCE_PREFIX + "type Ratio = Float\n"
        "shape Reading:\n"
        "    ratio: Ratio\n"
        'source readings: Reading = postgres.table("readings")\n'
        "table by_status:\n"
        "    from orders\n"
        "    group by status\n"
        "    select:\n"
        "        status\n"
        "        spread = stddev(amount)\n"
        "        score_spread = stddev(orders.score)\n"
        "    qualify:\n"
        "        spread > 1.0\n"
        "table ratio_spread:\n"
        "    from readings\n"
        "    select:\n"
        "        spread = stddev(ratio)\n"
    ).replace("stddev(", f"{function}(")

    assert _fields(_relation(tmp_path, source, "by_status")) == {
        "status": ("Text", "non_null"),
        "spread": NULLABLE_FLOAT,
        "score_spread": NULLABLE_FLOAT,
    }
    assert _fields(_relation(tmp_path, source, "ratio_spread")) == {
        "spread": NULLABLE_FLOAT
    }


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    select:\n        x = stddev(price)\n",
            (
                "PIE-S2314",
                "Aggregate function stddev expects Int or Float field argument, "
                "got Decimal",
            ),
        ),
        (
            "    select:\n        x = stddev(status)\n",
            (
                "PIE-S2314",
                "Aggregate function stddev expects Int or Float field argument, "
                "got Text",
            ),
        ),
        (
            "    select:\n        x = stddev()\n",
            ("PIE-S2309", "Aggregate function stddev expects 1 arguments, got 0"),
        ),
        (
            "    select:\n        x = stddev(amount, score)\n",
            ("PIE-S2309", "Aggregate function stddev expects 1 arguments, got 2"),
        ),
        (
            "    select:\n        stddev(amount)\n",
            ("PIE-S2313", "Aggregate stddev() projection requires an explicit alias"),
        ),
        (
            "    select:\n        x = stddev(sum(amount))\n",
            ("PIE-S2311", "Nested aggregate sum() is not supported"),
        ),
        (
            "    select:\n        x = stddev(amount) if True else 1.0\n",
            (
                "PIE-S2310",
                "Aggregate composition requires scalar calls or arithmetic over direct aggregates, group keys and literals; invalid composition around stddev(); select the stddev() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
        *(
            (
                body,
                (
                    "PIE-S2315",
                    "Aggregate function stddev requires a direct field argument; "
                    "expression arguments are not supported yet",
                ),
            )
            for body in (
                "    select:\n        x = stddev(amount + 1)\n",
                "    select:\n        x = stddev(1)\n",
                "    let w = amount\n    select:\n        x = stddev(w)\n",
            )
        ),
        *(
            (
                "    group by status\n    select:\n        status\n"
                f"        x = stddev(amount)\n    {clause}:\n"
                "        stddev(amount) > 1.0\n",
                (
                    "PIE-S2308",
                    f"Aggregate stddev() is not allowed in {clause} clause; use it "
                    "only as a direct aliased select projection",
                ),
            )
            for clause in ("having", "qualify")
        ),
    ],
)
@pytest.mark.parametrize("function", SPREADS)
def test_stddev_misuse_keeps_the_aggregate_diagnostics(
    tmp_path: Path, body: str, expected: tuple[str, str], function: str
) -> None:
    """Each of `stddev`, `variance`, `pvariance` and `pstdev` refuses a
    Decimal, a misplaced or composed call, an expression and a `let` name with
    the diagnostics of every aggregate, under its own name."""
    body = body.replace("stddev(", f"{function}(")
    code, message = expected
    source = SOURCE_PREFIX + "table t:\n    from orders\n" + body

    assert _errors(tmp_path, source) == [(code, message.replace("stddev", function))]


def test_median_and_quantile_of_an_int_or_float_field_are_a_nullable_float(
    tmp_path: Path,
) -> None:
    """`median(x)` and `quantile(x, q)` interpolate the non-None Int or Float
    values (pandas `Series.median` and `Series.quantile`), None for no value."""
    source = (
        SOURCE_PREFIX + "type Ratio = Float\n"
        "shape Reading:\n"
        "    ratio: Ratio\n"
        'source readings: Reading = postgres.table("readings")\n'
        "table by_status:\n"
        "    from orders\n"
        "    group by status\n"
        "    select:\n"
        "        status\n"
        "        middle = median(amount)\n"
        "        high = quantile(orders.score, 0.9)\n"
        "    having:\n"
        "        middle > 1.0\n"
        "table ratio_spread:\n"
        "    from readings\n"
        "    select:\n"
        "        low = quantile(ratio, 0.0)\n"
        "        top = quantile(ratio, 1.0)\n"
        "        middle = median(ratio)\n"
    )

    assert _fields(_relation(tmp_path, source, "by_status")) == {
        "status": ("Text", "non_null"),
        "middle": NULLABLE_FLOAT,
        "high": NULLABLE_FLOAT,
    }
    assert _fields(_relation(tmp_path, source, "ratio_spread")) == {
        "low": NULLABLE_FLOAT,
        "top": NULLABLE_FLOAT,
        "middle": NULLABLE_FLOAT,
    }


_LITERAL_Q = (
    "PIE-S2104",
    "Invalid arguments for aggregate quantile: q must be a Float literal from "
    "0.0 to 1.0, written in the call, such as quantile(x, 0.9)",
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        *(
            (
                f"    select:\n        x = {call}\n",
                (
                    "PIE-S2314",
                    f"Aggregate function {call.split('(')[0]} expects Int or Float "
                    f"field argument, got {got}",
                ),
            )
            for call, got in (
                ("median(price)", "Decimal"),
                ("quantile(price, 0.5)", "Decimal"),
                ("median(status)", "Text"),
            )
        ),
        (
            "    select:\n        x = quantile(amount, 1.5)\n",
            (
                "PIE-S2104",
                "Invalid arguments for aggregate quantile: q 1.5 is outside 0.0 to "
                "1.0; write a fraction such as 0.9 for the 90th percentile",
            ),
        ),
        ("    select:\n        x = quantile(amount, 1)\n", _LITERAL_Q),
        ("    select:\n        x = quantile(amount, -0.5)\n", _LITERAL_Q),
        ("    select:\n        x = quantile(amount, score)\n", _LITERAL_Q),
        (
            "    let w = amount\n    let q = 0.9\n    select x = quantile(w, q)\n",
            _LITERAL_Q,
        ),
        (
            "    let w = price\n    select x = median(w)\n",
            (
                "PIE-S2314",
                "Aggregate function median expects Int or Float field argument, got Decimal",
            ),
        ),
        (
            "    let q = 0.5\n    group by status\n    select:\n        status\n"
            "        x = quantile(amount, q)\n",
            _LITERAL_Q,
        ),
        (
            "    select:\n        x = quantile(amount)\n",
            ("PIE-S2309", "Aggregate function quantile expects 2 arguments, got 1"),
        ),
        (
            "    select:\n        x = median(amount, 0.5)\n",
            ("PIE-S2309", "Aggregate function median expects 1 arguments, got 2"),
        ),
        *(
            (
                body,
                (
                    "PIE-S2315",
                    "Aggregate function median requires a direct field argument; "
                    "expression arguments are not supported yet",
                ),
            )
            for body in (
                "    select:\n        x = median(amount + 1)\n",
                "    let w = amount + 1\n    select:\n        x = median(w)\n",
            )
        ),
        (
            "    select:\n        status\n        x = median(amount) "
            "window(partition by status)\n",
            (
                "PIE-S2103",
                "Aggregate window functions are not implemented: median; window "
                "aggregates are sum, count, avg, min and max",
            ),
        ),
    ],
)
def test_median_and_quantile_misuse_is_refused_with_a_hint(
    tmp_path: Path, body: str, expected: tuple[str, str]
) -> None:
    source = SOURCE_PREFIX + "table t:\n    from orders\n" + body

    assert _errors(tmp_path, source) == [expected]


def test_percentile_renames_require_a_known_input_row(tmp_path: Path) -> None:
    source = (
        'source raw = postgres.table("raw")\n'
        "query q:\n    from raw\n    let d = x\n"
        "    select m = median(d), h = quantile(d, 0.9)\n"
    )
    assert _errors(tmp_path, source) == [("PIE-S2102", "Unknown field: d")] * 2


def test_a_quantile_fraction_error_is_located_at_the_fraction(tmp_path: Path) -> None:
    source = (
        SOURCE_PREFIX + "table t:\n    from orders\n    select:\n"
        "        x = quantile(amount, 2.0)\n"
    )

    [error] = cli.check(tmp_path, source).json["diagnostics"]
    location = error["location"]
    assert (location["line"], location["column"]) == (10, 30)
    assert (location["end_line"], location["end_column"]) == (10, 33)


def _errors(tmp_path: Path, source: str) -> list[tuple[str, str]]:
    return [
        (d["code"], d["message"])
        for d in cli.check(tmp_path, source).json["diagnostics"]
        if d["severity"] == "error"
    ]


def _metadata(tmp_path: Path, source: str) -> Any:
    name = cli.source(tmp_path, source).name
    return cli.run("explain", name, "--format", "json", cwd=tmp_path).json.get(
        "metadata"
    )


def _relation(tmp_path: Path, source: str, name: str | None = None) -> dict[str, Any]:
    metadata = _metadata(tmp_path, source)
    assert metadata is not None, _errors(tmp_path, source)
    relations = metadata["relations"]
    if name is None:
        return relations[-1]
    (found,) = (item for item in relations if item["name"] == name)
    return found


def _fields(relation: dict[str, Any]) -> dict[str, tuple[str, str]]:
    return {
        field["name"]: (field["type"]["canonical_name"], field["nullability"])
        for field in relation["output_schema"]["fields"]
    }
