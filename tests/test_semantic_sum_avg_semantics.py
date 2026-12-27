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
        ("revenue", ("Int", "non_null")),
        ("score_total", ("Float", "non_null")),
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
        "revenue": ("Int", "non_null"),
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
                "use it only as a direct aliased select projection; "
                "to test each group, select it under a name after `group by`, "
                "such as `total = sum(x)`, and write `having total > 0`",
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
                "Aggregate function sum expects Int, Float, Decimal, or Duration field "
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
                "Aggregate function avg expects Int, Float, Decimal, or Duration field "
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
                "Aggregate function avg takes a field, fields and number literals joined by `+`, `-` and `*`, `Float(...)` of these, or a conditional of these, of an Int, Float, Decimal or Duration type; select the expression under a name in one query and `avg` that name in another that reads it with `from`",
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
            + "table paid_order_stats:\n    from orders\n    select:\n        revenue = sum(amount) if any(o.amount > 0 for o in orders) else 1\n",
            (
                "PIE-S2310",
                "An output that computes over sum() cannot hold `any(...)` over a relation; select the sum() under a name in one query, then compute with that name in another that reads it with `from`",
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
                "projections without GROUP BY; group by the other fields, or select only aggregates here and add the other columns in another query that reads this one with `from`",
            ),
        ),
        (
            SOURCE_PREFIX + "table paid_order_stats:\n"
            "    from orders\n"
            "    select:\n"
            "        mean_amount = mean(amount)\n",
            (
                "PIE-S2103",
                "Unknown function: mean; write `avg(amount)`",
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
    accepted = (
        grouped + "    select status, mean = avg(price)\n"
        "query rounded:\n"
        "    from per_status\n"
        "    select status, mean = round(mean, 2)\n"
    )
    for source, twice in ((composed, []), (accepted, ["PIE-S2115"])):
        found = cli.check(tmp_path, source).json["diagnostics"]
        # The warning of an average of a bare Decimal, and that of its second rounding.
        assert [item["code"] for item in found] == ["PIE-S2114", *twice]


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
                "got Decimal; compute it in Float with `stddev(Float(price))`",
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
            "    select:\n        x = stddev(amount) if any(o.amount > 0 for o in orders) else 1.0\n",
            (
                "PIE-S2310",
                "An output that computes over stddev() cannot hold `any(...)` over a relation; select the stddev() under a name in one query, then compute with that name in another that reads it with `from`",
            ),
        ),
        *(
            (
                body,
                (
                    "PIE-S2315",
                    "Aggregate function stddev takes a field or `Float(...)`; select "
                    "the expression under a name in one query and `stddev` that name "
                    "in another that reads it with `from`",
                ),
            )
            for body in (
                "    select:\n        x = stddev(amount + 1)\n",
                "    select:\n        x = stddev(1)\n",
                "    let w = amount\n    select:\n        x = stddev(w)\n",
            )
        ),
        (
            "    group by status\n    select:\n        status\n"
            "        x = stddev(amount)\n    qualify:\n"
            "        stddev(amount) > 1.0\n",
            (
                "PIE-S2308",
                "Aggregate stddev() is not allowed in qualify clause; use it only as "
                "a direct aliased select projection",
            ),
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
    "Invalid arguments for aggregate quantile: q must be a number with a dot from "
    "0.0 to 1.0, or a `let` of one, such as quantile(x, 0.9)",
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        *(
            (
                f"    select:\n        x = {call}\n",
                (
                    "PIE-S2314",
                    f"Aggregate function {call.split('(')[0]} expects Int, Float or "
                    f"Decimal field argument, got {got}",
                ),
            )
            for call, got in (
                ("quantile(status, 0.5)", "Text"),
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
            "    let w = amount\n    let q = amount\n    select x = quantile(w, q)\n",
            _LITERAL_Q,
        ),
        (
            "    let w = status\n    select x = median(w)\n",
            (
                "PIE-S2314",
                "Aggregate function median expects Int, Float or Decimal field "
                "argument, got Text",
            ),
        ),
        (
            "    let q = -0.5\n    group by status\n    select:\n        status\n"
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
                    "Aggregate function median takes a field or `Float(...)`; select "
                    "the expression under a name in one query and `median` that name "
                    "in another that reads it with `from`",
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


MONEY_SOURCE = (
    "shape Line:\n"
    "    price: Decimal(15, 2)\n"
    'source lines: Line = postgres.table("lines")\n'
)


def test_median_and_quantile_of_a_decimal_are_a_nullable_decimal(
    tmp_path: Path,
) -> None:
    source = (
        MONEY_SOURCE + "table t:\n    from lines\n    let w = price\n    select:\n"
        "        m = median(w)\n"
        "        high = quantile(price, 0.99)\n"
        "        f = median(Float(price))\n"
    )

    assert _fields(_relation(tmp_path, source, "t")) == {
        "m": ("Decimal", "nullable"),
        "high": ("Decimal", "nullable"),
        "f": NULLABLE_FLOAT,
    }


@pytest.mark.parametrize(
    "call",
    (
        "sum(Float(price))",
        "avg(Float(price))",
        "median(Float(price))",
        "quantile(Float(price), 0.9)",
        "stddev(Float(price))",
        "variance(Float(price))",
        "min(Float(price))",
        "max(Float(w))",
        "max(Float(w) * 2.0)",
        "Float(sum(price))",
        "Float(sum(price)) / count(price)",
    ),
)
def test_a_float_conversion_stands_in_and_around_an_aggregate(
    tmp_path: Path, call: str
) -> None:
    source = (
        MONEY_SOURCE + "table t:\n    from lines\n    let w = price\n"
        f"    select:\n        x = {call}\n"
    )
    assert _errors(tmp_path, source) == []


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


MONEY_PREFIX = (
    "type Money = Decimal(15, 2)\n"
    "shape Line:\n"
    "    flag: Text\n"
    "    qty: Int\n"
    "    price: Money\n"
    "    discount: Decimal(15, 2)\n"
    'source lines: Line = postgres.table("lines")\n'
    "def net(p: Decimal, d: Decimal) -> Decimal: return p - p * d\n"
    "query q:\n"
    "    from lines\n"
    "    group by flag\n"
)
SUM_RULE = (
    "takes a field, fields and number literals joined by `+`, `-` and `*`, "
    "`Float(...)` of these, or a conditional of these, of an Int, Float, Decimal or Duration type"
)
STAGED = (
    "select `v = x if test else None` in one query, then `sum(v)` in another that "
    "reads it with `from`, which skips the None rows"
)
STAGING = (
    "select the expression under a name in one query and `{0}` that name in "
    "another that reads it with `from`"
)


@pytest.mark.parametrize(
    ("select", "expected"),
    [
        # A number literal joins the fields of a Decimal sum.
        ("revenue = sum(price * (1 - discount)), taxed = avg(price * 1.07)", None),
        # A quotient is staged alone: only `+`, `-` and `*` stand in the argument.
        (
            "mean = avg(price / qty)",
            (
                "PIE-S2315",
                f"Aggregate function avg {SUM_RULE}; " + STAGING.format("avg"),
            ),
        ),
        (
            "unit = sum(qty / 2)",
            (
                "PIE-S2315",
                f"Aggregate function sum {SUM_RULE}; " + STAGING.format("sum"),
            ),
        ),
        (
            "unit = sum(len(flag) * 2)",
            (
                "PIE-S2315",
                f"Aggregate function sum {SUM_RULE}; " + STAGING.format("sum"),
            ),
        ),
        # A conditional of what the aggregate takes is an argument as it stands; one
        # of another value is staged, as that value alone is.
        ("mail = sum(price if qty > 1 else None)", None),
        (
            "mail = sum(qty if qty > 1 else 0), mean = avg(price * 2 if qty > 1 else 0)",
            None,
        ),
        (
            "mail = sum(qty / 2 if qty > 1 else None)",
            ("PIE-S2315", f"Aggregate function sum {SUM_RULE}; {STAGED}"),
        ),
        (
            "mail = sum(x.price for x in group if x.qty > 1)",
            (
                "PIE-S2314",
                "Aggregate function sum of a generator adds an Int field of x; a "
                "Float or Decimal sum is not available yet; write the test in the "
                "argument: `sum(price if test else None)`, which leaves the other rows "
                "out",
            ),
        ),
        (
            "m = stddev(price)",
            (
                "PIE-S2314",
                "Aggregate function stddev expects Int or Float field argument, "
                "got Money (Decimal(15, 2)); compute it in Float with "
                "`stddev(Float(price))`",
            ),
        ),
        ("m = stddev(Float(price)), n = median(price)", None),
        # The ways the rule names pass check.
        ("a = sum(price - price * discount), b = sum(net(price, discount))", None),
        (
            "revenue = sum(net)\n"
            "query staged:\n    from lines\n"
            "    select flag, net = price * (1 - discount)\n",
            None,
        ),
        (
            "mail = sum(v), n = sum(w)\n"
            "query staged:\n    from lines\n"
            "    select flag, v = price if qty > 1 else None, w = qty if qty > 1 else None\n",
            None,
        ),
        (
            "unit = sum(half), n = sum(width)\n"
            "query staged:\n    from lines\n"
            "    select flag, half = qty / 2, width = len(flag) * 2\n",
            None,
        ),
    ],
)
def test_sum_avg_refusals_state_the_rule_and_the_way(
    tmp_path: Path, select: str, expected: tuple[str, str] | None
) -> None:
    source = MONEY_PREFIX + f"    select flag, {select}\n"
    if "query staged" in select:
        source = source.replace(
            "    from lines\n    group by", "    from staged\n    group by"
        )
    assert _errors(tmp_path, source) == ([expected] if expected else [])


@pytest.mark.parametrize(
    ("lets", "read", "written"),
    [
        ("let t = price / qty", "avg(t)", "avg(price / qty)"),
        ("let t = price / qty", "sum(t * 2)", "sum(price / qty * 2)"),
        (
            "let v = qty / 2 if qty > 1 else None",
            "sum(v)",
            "sum(qty / 2 if qty > 1 else None)",
        ),
        ("let t = qty / 2", "sum(t)", "sum(qty / 2)"),
        ("let t = qty % 2", "sum(t + 1)", "sum(qty % 2 + 1)"),
        (
            "let a = qty % 2\n    let b = a",
            "sum(qty * b)",
            "sum(qty * (qty % 2))",
        ),
    ],
)
def test_sum_avg_ways_read_a_let_name_as_its_value(
    tmp_path: Path, lets: str, read: str, written: str
) -> None:
    # PL.48 (1): the message, its way included, is the one of the value written
    # in place.
    def found(body: str, let_lines: str = "") -> list[tuple[str, str, str | None]]:
        source = (
            MONEY_PREFIX.replace("    from lines\n", "    from lines\n" + let_lines)
            + f"    select flag, s = {body}\n"
        )
        return [
            (d["code"], d["message"], d["suggestion"])
            for d in cli.check(tmp_path, source).json["diagnostics"]
            if d["severity"] == "error"
        ]

    expected = found(written)
    assert [code for code, _, way in expected] == ["PIE-S2315"]
    assert expected[0][2] is not None
    assert found(read, f"    {lets}\n") == expected


UNTYPED_PREFIX = (
    "type Money = Decimal(15, 2)\n"
    "shape Line:\n"
    "    flag: Text\n"
    "    ok: Bool\n"
    "    qty: Int\n"
    "    rate: Float\n"
    "    price: Money\n"
    "    discount: Decimal(15, 2)\n"
    "    shipped: Timestamp\n"
    'source lines: Line = postgres.table("lines")\n'
    "query q:\n"
    "    from lines\n"
)
DECIMAL_FLOAT = "a Decimal does not mix with a Float in `+`, `-` or `*`, here {}"
DIVIDED_FLOAT = "a Decimal does not mix with a Float in `/` or `%`, here {}"


@pytest.mark.parametrize(
    ("lets", "argument", "cause"),
    [
        ("", "sum(price and rate)", "`and` of Decimal and Float has no type"),
        ("", "sum(price or rate)", "`or` of Decimal and Float has no type"),
        ("", "sum(len(flag) / 2 + flag)", "`+` of Int and Text has no type"),
        ("", "sum(qty if flag else 0)", "the test of a conditional is Text, not Bool"),
        ("", "sum(flag == 3)", "`==` does not compare Text and Int"),
        (
            "",
            "sum(shipped + shipped)",
            "a Timestamp takes only `+` and `-` of a Duration, and `-` of another "
            "Timestamp",
        ),
        ("", "sum(-flag)", "`-` of Text has no type"),
    ],
)
def test_an_argument_without_a_type_names_its_cause(
    tmp_path: Path, lets: str, argument: str, cause: str
) -> None:
    # The cause PIE-S2105 gives outside an aggregate, at the first part without a type
    # whose operands have types; no way exists for such an argument.
    name = argument.split("(", 1)[0]
    source = (
        UNTYPED_PREFIX + lets + f"    group by flag\n    select flag, s = {argument}\n"
    )
    found = [
        (d["code"], d["message"], d["suggestion"])
        for d in cli.check(tmp_path, source).json["diagnostics"]
        if d["severity"] == "error"
    ]
    tail = f"{cause}, and no {name} of it exists yet"
    assert found == [
        ("PIE-S2315", f"Aggregate function {name} {SUM_RULE}; {tail}", tail)
    ]


DIFFERENT_BRANCHES = "the branches of a conditional differ, here {}"


@pytest.mark.parametrize(
    ("lets", "argument", "cause", "way", "staged"),
    [
        # A `/` that reads a Float gives a Float, which meets the Decimal.
        ("", "sum(rate / 2 * price)", DECIMAL_FLOAT, "rate / 2 * Float(price)", True),
        ("", "avg(price * rate)", DECIMAL_FLOAT, "Float(price) * rate", False),
        (
            "",
            "sum(rate + lines.price)",
            DECIMAL_FLOAT,
            "rate + Float(lines.price)",
            False,
        ),
        ("", "sum(price % rate)", DIVIDED_FLOAT, "Float(price) % rate", True),
        ("", "avg(rate / price)", DIVIDED_FLOAT, "rate / Float(price)", True),
        (
            "    let w = rate * 2\n",
            "avg(w * price)",
            DECIMAL_FLOAT,
            "w * Float(price)",
            False,
        ),
        ("", "median(price * rate)", DECIMAL_FLOAT, "Float(price) * rate", True),
        (
            "",
            "quantile(price * rate, 0.9)",
            DECIMAL_FLOAT,
            "Float(price) * rate",
            True,
        ),
        (
            "",
            "sum(price if ok else rate)",
            DIFFERENT_BRANCHES,
            "Float(price)` for `price",
            False,
        ),
        ("", "max(price * rate)", DECIMAL_FLOAT, "Float(price) * rate", False),
        (
            "    let w = rate * 2\n",
            "min(price - w)",
            DECIMAL_FLOAT,
            "Float(price) - w",
            False,
        ),
        ("", "min(rate / price)", DIVIDED_FLOAT, "rate / Float(price)", True),
        (
            "",
            "max(rate if ok else qty)",
            DIFFERENT_BRANCHES,
            "Float(qty)` for `qty",
            False,
        ),
        (
            "",
            "count(rate if ok else qty)",
            DIFFERENT_BRANCHES,
            "Float(qty)` for `qty",
            False,
        ),
        (
            "",
            "count_distinct(rate if ok else qty)",
            DIFFERENT_BRANCHES,
            "Float(qty)` for `qty",
            True,
        ),
    ],
)
def test_a_value_beside_a_float_names_the_form_that_converts_it(
    tmp_path: Path, lets: str, argument: str, cause: str, way: str, staged: bool
) -> None:
    """The form checks as the message says: in the aggregate, or in a query before it."""
    name, inner = argument.removesuffix(")").removesuffix(", 0.9").split("(", 1)
    source = UNTYPED_PREFIX + lets + "    group by flag\n    select flag, s = {}\n"
    [(code, message)] = _errors(tmp_path, source.format(argument))
    assert code == "PIE-S2315"
    types = cause.split("here", 1)[0]
    assert types in message
    written = f"; write `{way}`"
    converted, _, replaced = way.partition("` for `")
    form = inner.replace(replaced, converted) if replaced else converted
    if not staged:
        assert message.endswith(written)
        assert _errors(tmp_path, source.format(argument.replace(inner, form))) == []
        return
    assert message.endswith(f"{written} and {STAGING.format(name)}")
    before = "table before:\n    from lines\n    select flag, v = " + form + "\n"
    after = f"query q:\n    from before\n    group by flag\n    select flag, s = {name}(v{', 0.9' if name == 'quantile' else ''})\n"
    assert _errors(tmp_path, UNTYPED_PREFIX.split("query q")[0] + before + after) == []


@pytest.mark.parametrize(
    ("lets", "argument", "way"),
    [
        ("", "stddev(lines.price)", "stddev(Float(lines.price))"),
        ("", "variance(price * qty)", "variance(Float(price * qty))"),
        ("", "variance(lines.price * 2)", "variance(Float(lines.price * 2))"),
        ("    let w = price\n", "pstdev(w)", "pstdev(Float(w))"),
        ("    let w = round(price, 1)\n", "pstdev(w)", None),
        ("", "stddev(code)", None),
    ],
)
def test_a_statistic_of_a_decimal_names_the_argument_as_written(
    tmp_path: Path, lets: str, argument: str, way: str | None
) -> None:
    """After a JOIN a bare name can be of two inputs; and an alias whose name holds the
    word Decimal is no Decimal."""
    prefix = "type DecimalCode = Text\n" + UNTYPED_PREFIX.replace(
        "    ok: Bool\n", "    ok: Bool\n    code: DecimalCode\n"
    )
    prefix = prefix.replace(
        "query q:\n    from lines\n",
        "shape Item:\n    qty: Int\n    price: Money\n    k = unique(qty)\n"
        'source items: Item = postgres.table("items")\n'
        "query q:\n    from lines\n    left join items on items.qty == lines.qty\n",
    )
    lets = lets.replace("price", "lines.price")
    argument = argument.replace("price * qty", "lines.price * lines.qty")
    way = way and way.replace("price * qty", "lines.price * lines.qty")
    source = prefix + lets + "    select s = {}\n"
    [(code, message)] = _errors(tmp_path, source.format(argument))
    assert code == "PIE-S2314"
    if way is None:
        assert "; " not in message
    else:
        assert message.endswith(f"; compute it in Float with `{way}`")
        assert _errors(tmp_path, source.format(way)) == []


def test_a_source_without_a_shape_takes_a_conditional_sum(tmp_path: Path) -> None:
    # As `sum(x)` does. A generator reads no field of such a row (PIE-S2334).
    source = (
        'source raw = postgres.table("raw")\n'
        "query q:\n    from raw\n    group by f\n"
        "    select f, s = sum(x if y > 1 else None)\n"
    )
    assert _errors(tmp_path, source) == []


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
