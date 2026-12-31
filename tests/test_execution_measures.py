"""Measures of several relations (docs/language.md, "Models, paths and measures") through
`execute()`. The expected rows are those that the page states for every target: each measure
over the rows of its own relation that the group reaches, and one row for each group."""

from __future__ import annotations

import json
from datetime import date
from decimal import Decimal
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_measure_plans as plans
import _pietto_sql_measures as world
import _pietto_sql_totals as totals
from _pietto_execution_duckdb import checked

from pietto import execution

D = Decimal
# In the shared rows a nation has orders without lines, an order has no nation (its group is
# None), a line has no order, and a customer of an order does not exist.
ROWS: dict[str, tuple[tuple[Any, ...], ...]] = {
    "m03": (
        ("ALGERIA", 2, D("150.00"), D("6.00")),
        ("BRAZIL", 1, D("70.00"), D("5.00")),
        ("FRANCE", 2, D("50.00"), D("11.00")),
        (None, 2, D("15.00"), D(0)),
    ),
    # The total of orders counts an order once for each ship mode of its lines.
    "by_ship_mode": (
        ("AIR", D("200.00"), D("13.00")),
        ("RAIL", D("150.00"), D("5.00")),
        ("SHIP", D("30.00"), D("4.00")),
        (None, D("35.00"), D(0)),
    ),
    # Every line of an order that has an AIR line, not the AIR lines alone.
    "air_orders": (
        ("ALGERIA", 1, D("3.00")),
        ("BRAZIL", 1, D("5.00")),
        ("FRANCE", 1, D("11.00")),
    ),
    "spine": (
        ("ALGERIA", 2, D("6.00")),
        ("BRAZIL", 1, D("5.00")),
        ("FRANCE", 2, D("11.00")),
        (None, 1, D(0)),
    ),
    # The line of order 99 belongs to no order.
    "one_row": ((D("285.00"), D("22.00")),),
    "one_path_measure": (("1-URGENT", 3, 3), ("5-LOW", 4, 3)),
    "two_ways": (
        ("ALGERIA", "AUTO", 1, D("150.00"), D("6.00")),
        ("BRAZIL", "BUILD", 1, D("70.00"), D("5.00")),
        ("FRANCE", "BUILD", 1, D("50.00"), D("11.00")),
        (None, "AUTO", 1, D("10.00"), D(0)),
    ),
    # The JOIN repeats each line for each line of its order.
    "basket": (("AIR", 6, D("27.00")), ("RAIL", 3, D("6.00")), ("SHIP", 2, D("11.00"))),
    # The JOIN repeats each order for each order of its customer.
    "peers": (("1-URGENT", 5, D("270.00")), ("5-LOW", 6, D("215.00"))),
    "group_tests": (
        ("ALGERIA", 2, True, False),
        ("BRAZIL", 1, True, True),
        ("FRANCE", 2, True, False),
        (None, 2, False, True),
    ),
    # Measures of two relations in one expression.
    "across_anchors": (
        ("ALGERIA", D("28.75"), D("100.00"), D("-92.50")),
        ("BRAZIL", D(50), D("70.00"), D("-20.00")),
        ("FRANCE", D("46.5"), D("30.00"), D("43.00")),
        (None, D(0), D("10.00"), D("-15.00")),
    ),
    # `having`, the window and `limit` read the joined groups.
    "filtered_and_ranked": (("FRANCE", D("11.00"), 1), ("ALGERIA", D("6.00"), 2)),
}
# The sources that each query reads; the attempt takes no other.
READ = {name: tuple(world.FIELDS) for name in (*ROWS, "counts")} | {
    "by_ship_mode": ("orders", "lineitem"),
    "one_row": ("orders", "lineitem"),
    "one_path_measure": ("customer", "orders"),
    "basket": ("lineitem",),
    "peers": ("orders",),
}


# A count has no fan-out rule of its own, so only the plan names the keys that keep it right.
COUNTS = """    from orders
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_count
        lines.line_count
    order by n_name
"""


def _duckdb(
    root: Path,
    body: str,
    head: str = "query q:\n",
    key: str = "Int",
    models: str = plans.MODELS,
) -> execution.CompiledQuery:
    world.write_keyed(root, "duckdb", key, models + head + body)
    return checked(
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="q",
            dialect="duckdb",
            emission_contract="contract.json",
        )
    )


def _inputs(
    read: tuple[str, ...], rows: dict[str, list[tuple[Any, ...]]], key: str = "Int"
) -> tuple[execution.DuckDBArrowInput, ...]:
    pytest.importorskip("duckdb")
    pa: Any = pytest.importorskip("pyarrow")
    types = {
        "Int": pa.int64(),
        "Text": pa.string(),
        "Date": pa.date32(),
        "Decimal": pa.decimal128(15, 2),
        "UUID": pa.binary(16),
        "Bytes": pa.binary(),
    }
    parsed: dict[str, Any] = {"Date": date.fromisoformat, "Decimal": Decimal}

    def table(name: str) -> Any:
        fields = world.fields(name, key)
        columns = [
            pa.array([parsed.get(kind, lambda v: v)(row[i]) for row in rows[name]])
            if rows[name]
            else pa.array([], types[kind])
            for i, (_, kind) in enumerate(fields)
        ]
        schema = pa.schema([pa.field(f, types[k], False) for f, k in fields])
        return pa.table(
            [c.cast(t) for c, t in zip(columns, schema.types, strict=True)],
            schema=schema,
        )

    return tuple(execution.DuckDBArrowInput(name, table(name)) for name in read)


def _run(
    query: execution.CompiledQuery,
    access: tuple[execution.DuckDBArrowInput, ...],
    parameters: dict[str, Any] | None = None,
) -> list[tuple[Any, ...]]:
    pa: Any = pytest.importorskip("pyarrow")
    with execution.execute(
        query,
        route="duckdb_arrow",
        access=access,
        premise=None,
        parameters=parameters,
    ) as result:
        return [
            tuple(row.values())
            for batch in result
            for row in pa.record_batch(batch).to_pylist()
        ]


@pytest.mark.parametrize("name", ROWS)
def test_a_plan_of_several_selects_gives_each_measure_its_own_rows_on_duckdb(
    tmp_path: Path, name: str
) -> None:
    query = _duckdb(tmp_path / name, plans.PAIRS[name][0])
    rows = _run(query, _inputs(READ[name], world.ROWS))
    assert rows == list(ROWS[name])


# The rows of a measure repeat, and the key of the orders names each once.
KEYED = {
    "by_ship_mode": plans.PAIRS["by_ship_mode"][0],
    "peers": plans.PAIRS["peers"][0],
    "basket": plans.PAIRS["basket"][0],
    "by_count": """    from orders
    group by lines.l_shipmode
    select:
        lines.l_shipmode
        order_count
    order by l_shipmode
""",
    "from_lines": """    from lineitem
    group by l_shipmode
    select:
        l_shipmode
        line_quantity
        order.order_total
    order by l_shipmode
""",
}
KEYED_ROWS = {name: ROWS[name] for name in ("by_ship_mode", "peers", "basket")} | {
    "by_count": (("AIR", 3), ("RAIL", 2), ("SHIP", 1), (None, 3)),
    "from_lines": (
        ("AIR", D("21.00"), D("200.00")),
        ("RAIL", D("5.00"), D("150.00")),
        ("SHIP", D("4.00"), D("30.00")),
    ),
}


@pytest.mark.parametrize("key", ("UUID", "Bytes"))
def test_a_row_is_counted_by_its_uuid_or_bytes_key_on_duckdb(
    tmp_path: Path, key: str
) -> None:
    query = _duckdb(tmp_path / "q", "", world.KEY_ALONE, key)
    access = _inputs(("orders",), world.rows(key), key)
    assert _run(query, access) == world.KEY_ALONE_ROWS


@pytest.mark.parametrize("name", KEYED)
def test_a_uuid_key_names_the_rows_on_duckdb(tmp_path: Path, name: str) -> None:
    key = "UUID"
    query = _duckdb(tmp_path / "q", KEYED[name], key=key)
    read = READ.get(name, ("orders", "lineitem"))
    given = world.rows(key)
    assert _run(query, _inputs(read, given, key)) == list(KEYED_ROWS[name])

    # The route checks that key too.
    source = "lineitem" if name == "basket" else "orders"
    twice = given | {source: given[source] * 2}
    with pytest.raises(execution.AttemptFailed) as caught:
        _run(query, _inputs(read, twice, key))
    assert caught.value.detail == "source_key_duplicate"


def test_a_group_without_orders_or_lines_is_no_error_on_duckdb(tmp_path: Path) -> None:
    """Without orders a grouped query has no row, and one without GROUP BY has one."""
    rows = world.ROWS | {"orders": []}
    grouped = _duckdb(tmp_path / "grouped", plans.PAIRS["m03"][0])
    assert _run(grouped, _inputs(READ["m03"], rows)) == []
    single = _duckdb(tmp_path / "single", plans.PAIRS["one_row"][0])
    assert _run(single, _inputs(READ["one_row"], rows)) == [(0, 0)]


@pytest.mark.parametrize(
    ("name", "source", "fields", "count"),
    (
        # A path to one row, read by the group key: the sum would add an order twice.
        ("m03", "customer", ("c_custkey",), 4),
        ("m03", "nation", ("n_nationkey",), 4),
        # The step back from the lines to their order.
        ("m03", "orders", ("o_orderkey",), 7),
        ("counts", "customer", ("c_custkey",), 4),
        ("counts", "orders", ("o_orderkey",), 7),
        ("one_path_measure", "customer", ("c_custkey",), 4),
        # The key by which a repeated row is found again.
        ("by_ship_mode", "orders", ("o_orderkey",), 7),
        ("basket", "lineitem", ("l_orderkey", "l_linenumber"), 7),
        ("peers", "orders", ("o_orderkey",), 7),
    ),
)
def test_the_duckdb_route_checks_each_key_that_a_plan_relies_on(
    tmp_path: Path, name: str, source: str, fields: tuple[str, ...], count: int
) -> None:
    body = COUNTS if name == "counts" else plans.PAIRS[name][0]
    query = _duckdb(tmp_path / name, body)
    twice = world.ROWS | {source: world.ROWS[source] * 2}
    with pytest.raises(execution.AttemptFailed) as caught:
        _run(query, _inputs(READ[name], twice))
    failure, primary = caught.value, caught.value.failure
    assert (failure.code, failure.detail) == ("PIE-R2007", "source_key_duplicate")
    assert primary.relation == ("arrow", source)
    assert (primary.key_fields, primary.count) == (fields, count)


def test_a_key_that_no_plan_relies_on_is_not_checked_on_duckdb(tmp_path: Path) -> None:
    """A line that stands twice is two lines of its order."""
    query = _duckdb(tmp_path / "m03", plans.PAIRS["m03"][0])
    twice = world.ROWS | {"lineitem": world.ROWS["lineitem"] * 2}
    quantities = [row[3] for row in _run(query, _inputs(READ["m03"], twice))]
    assert quantities == [D("12.00"), D("10.00"), D("22.00"), 0]


def test_a_parameter_filters_every_branch_on_duckdb(tmp_path: Path) -> None:
    body = """    from orders
    where o_totalprice >= least
    group by customer.nation.n_name
    select:
        customer.nation.n_name
        order_count
        lines.line_quantity
    order by n_name
"""
    query = _duckdb(tmp_path / "q", body, "query q(least: Decimal(15, 2)):\n")
    rows = _run(query, _inputs(READ["m03"], world.ROWS), {"least": D("50.00")})
    assert rows == [("ALGERIA", 2, D("6.00")), ("BRAZIL", 1, D("5.00"))]


# The seven orders come to 285.00, and those of a nation to the groups of it.
_SHARES = (
    ("ALGERIA", D("150.00"), D("0.526315789474")),
    ("BRAZIL", D("70.00"), D("0.245614035088")),
    ("FRANCE", D("50.00"), D("0.175438596491")),
    (None, D("15.00"), D("0.052631578947")),
)
_JANUARY, _FEBRUARY = date(1995, 1, 1), date(1995, 2, 1)
TOTALS: dict[str, tuple[tuple[str, ...], tuple[tuple[Any, ...], ...]]] = {
    "shares": (("nation", "customer", "orders"), _SHARES),
    "share_of_the_model": (("nation", "customer", "orders"), _SHARES),
    "by_a_key_with_none": (
        ("nation", "customer", "orders"),
        (
            ("ALGERIA", _JANUARY, 1, D("150.00"), 2),
            ("ALGERIA", _FEBRUARY, 1, D("150.00"), 3),
            ("BRAZIL", _FEBRUARY, 1, D("70.00"), 3),
            ("FRANCE", _JANUARY, 1, D("50.00"), 2),
        ),
    ),
    "a_key_that_is_never_none": (
        ("orders",),
        (
            ("1-URGENT", 10, D("100.00"), D("190.00")),
            ("1-URGENT", 20, D("70.00"), D("190.00")),
            ("1-URGENT", 40, D("20.00"), D("190.00")),
            ("5-LOW", 10, D("50.00"), D("95.00")),
            ("5-LOW", 30, D("10.00"), D("95.00")),
            ("5-LOW", 40, D("30.00"), D("95.00")),
            ("5-LOW", 77, D("5.00"), D("95.00")),
        ),
    ),
    # The groups that `having` drops count in the total.
    "filtered_and_ranked": (
        ("orders",),
        (
            (10, D("150.00"), D("0.526315789474"), 1),
            (20, D("70.00"), D("0.245614035088"), 2),
        ),
    ),
    # Those that `where` drops do not.
    "some_rows": (("orders", "lineitem"), ((10, 1, 3), (20, 1, 3), (40, 1, 3))),
    # The mean of the orders is no mean of the customers' means.
    "an_expression_of_totals": (
        ("orders",),
        (
            (10, D("75.0"), D("40.7")),
            (20, D("70.0"), D("40.7")),
            (30, D("10.0"), D("40.7")),
            (40, D("25.0"), D("40.7")),
            (77, D("5.0"), D("40.7")),
        ),
    ),
    "one_row": (("orders",), ((7, 7),)),
    "groups_beside_a_total": (
        ("orders",),
        tuple((customer, 7) for customer in (10, 20, 30, 40, 77)),
    ),
    # The groups add up to 415.00: an order with lines of two ship modes stands in two of them.
    "overlapping_groups": (
        ("orders", "lineitem"),
        (
            ("AIR", D("200.00"), D("285.00"), D("0.590909090909")),
            ("RAIL", D("150.00"), D("285.00"), D("0.227272727273")),
            ("SHIP", D("30.00"), D("285.00"), D("0.181818181818")),
            (None, D("35.00"), D("285.00"), D(0)),
        ),
    ),
    "totals_by_a_path_to_many_rows": (
        ("orders", "lineitem"),
        (
            ("AIR", "1-URGENT", D("6.00"), D("200.00"), D("8.00")),
            ("AIR", "5-LOW", D("7.00"), D("200.00"), D("14.00")),
            ("RAIL", "1-URGENT", D("2.00"), D("150.00"), D("8.00")),
            ("RAIL", "5-LOW", D("3.00"), D("150.00"), D("14.00")),
            ("SHIP", "5-LOW", D("4.00"), D("30.00"), D("14.00")),
            (None, "1-URGENT", D(0), D("35.00"), D("8.00")),
            (None, "5-LOW", D(0), D("35.00"), D("14.00")),
        ),
    ),
}


def _totals(root: Path, body: str) -> execution.CompiledQuery:
    return _duckdb(root, body, models=totals.MODELS)


@pytest.mark.parametrize("name", TOTALS)
def test_a_total_counts_each_row_that_where_keeps_on_duckdb(
    tmp_path: Path, name: str
) -> None:
    body = totals.PAIRS[name][0] if name in totals.PAIRS else totals.MERGED[name]
    read, expected = TOTALS[name]
    rows = _run(_totals(tmp_path / name, body), _inputs(read, world.ROWS))
    assert rows == list(expected)


def test_a_total_of_no_rows_is_that_of_its_aggregate_on_duckdb(tmp_path: Path) -> None:
    """A sum and a count are 0, a mean is None, and a share in a model divides by no 0."""
    body = """    from orders
    select:
        everything = total(order_total)
        written = total(sum(o_totalprice))
        number = total(order_count)
        mean = total(avg(o_totalprice))
        order_share
"""
    none = world.ROWS | {"orders": []}
    rows = _run(_totals(tmp_path / "q", body), _inputs(("orders",), none))
    assert rows == [(D(0), D(0), 0, None, None)]


def test_the_duckdb_route_checks_the_keys_of_a_total(tmp_path: Path) -> None:
    """The groups read no line here, so only the total relies on the key of the orders."""
    body = """    from orders
    group by o_custkey
    select:
        o_custkey
        lines_of_all = total(lines.line_count)
"""
    query = _totals(tmp_path / "q", body)
    twice = world.ROWS | {"orders": world.ROWS["orders"] * 2}
    with pytest.raises(execution.AttemptFailed) as caught:
        _run(query, _inputs(("orders", "lineitem"), twice))
    primary = caught.value.failure
    assert (primary.detail, primary.key_fields) == (
        "source_key_duplicate",
        ("o_orderkey",),
    )


@pytest.mark.parametrize(
    "value",
    (
        "max(l_quantity) / max(l_extendedprice) * total(max(l_discount))",
        "total(max(l_quantity)) / total(max(l_extendedprice)) * max(l_discount)",
        "total(max(l_quantity) / max(l_extendedprice)) * max(l_discount)",
        "avg(l_quantity) * total(max(l_discount))",
        "total(avg(l_quantity)) * max(l_discount)",
        "ratio * total(max(l_discount))",
        "total(mean_qty) * max(l_discount)",
        "avg(1.00 if l_linenumber == 1 else 0.00) * total(max(l_discount))",
        "avg(l_quantity) * total(max(l_discount)) * (total(n) / 12)",
        "max(l_quantity) / max(l_extendedprice) * max(l_discount) * (total(n2) / n2)",
        "avg(l_quantity) * total(max(l_discount)) * (n3 / total(n3, by l_orderkey))",
        "avg(l_quantity) * max(l_discount) * (total(last_line) / last_line)",
        "avg(l_quantity) * max(l_discount) * total(factor)",
        "avg(l_quantity) * max(l_discount) * (nullif(total(n2), 0) / n2)",
        "ratio * max(l_discount) * share",
        "avg(l_quantity) * max(l_discount) * (total(filled) / filled)",
        "avg(l_quantity) * max(l_discount) * (total(direction) / direction)",
        "avg(l_quantity) * max(l_discount) * (total(remainder) / remainder)",
        "avg(l_quantity) * max(l_discount) * (total(pairs) / pairs)",
        "avg(l_quantity) * max(l_discount) * (total(mod_sign) / mod_sign)",
    ),
)
def test_round_across_totals_keeps_the_exact_half_cent(
    tmp_path: Path, value: str
) -> None:
    # 1/12 times 0.06 is exactly half a cent. A 12-place quotient falls just short.
    data = [
        (1, i, "1.00" if i == 1 else "0.00", "12.00", "0.06", "AIR")
        for i in range(1, 13)
    ]
    body = f"""    from lineitem
    group by l_orderkey
    select:
        positive = round({value}, 2)
        negative = round(-({value}), 2)
        even = round({value}, 2, "half_even")
"""
    models = """model lineitem:
    ratio = max(l_quantity) / max(l_extendedprice)
    mean_qty = avg(l_quantity)
    n = count()
    n2 = n
    n3 = n2
    largest = max(l_linenumber)
    last_line = largest
    factor = max(l_linenumber) / max(l_linenumber)
    share = n2 / total(n2)
    filled = coalesce(None, None, n2, 0)
    direction = sign(-max(l_extendedprice))
    remainder = 13 % n2
    pairs = n / 2
    mod_sign = sign(max(l_extendedprice) % 13)

"""
    query = _duckdb(tmp_path / "q", body, models=models)
    rows = _run(query, _inputs(("lineitem",), {"lineitem": data}))
    assert rows == [(D("0.01"), D("-0.01"), D("0.00"))]
    assert query.emission is not None
    assert "PIE-S2115" not in [
        d["code"] for d in json.loads(query.emission)["diagnostics"]
    ]


def test_a_round_in_a_guard_across_totals_keeps_its_average(tmp_path: Path) -> None:
    data = [
        (1, i, "1.00" if i == 1 else "0.00", "12.00", "0.06", "AIR")
        for i in range(1, 13)
    ]
    body = """    from lineitem
    group by l_orderkey
    select:
        one = total(round(avg(l_quantity) * max(l_discount), 2)) if count() > 0 else None
        both = exact if total(count()) > 0 else None
        guarded = round(avg(l_quantity) * (count() / nullif(total(count()) - 12, 0)), 2)
"""
    models = """model lineitem:
    exact = round(avg(l_quantity) * max(l_discount), 2)

"""
    query = _duckdb(tmp_path / "q", body, models=models)
    rows = _run(query, _inputs(("lineitem",), {"lineitem": data}))
    assert rows == [(D("0.01"), D("0.01"), None)]


@pytest.mark.parametrize(
    "factor",
    (
        "total(count()) / count() window()",
        "count(max(l_discount)) window() / total(count())",
        "total(count()) / rank() window(order by l_orderkey)",
        "dense_rank() window(order by l_orderkey) / total(count())",
        "total(count()) / row_number() window(order by l_orderkey)",
        "ntile(1) window(order by l_orderkey) / total(count())",
    ),
)
def test_an_integer_window_factor_keeps_the_exact_half_cent(
    tmp_path: Path, factor: str
) -> None:
    data = [(1, 1, "1.00", "12.00", "0.06", "AIR")]
    value = f"max(l_quantity) / max(l_extendedprice) * max(l_discount) * ({factor})"
    body = f"""    from lineitem
    group by l_orderkey
    select:
        positive = round({value}, 2)
        negative = round(-({value}), 2)
        even = round({value}, 2, "half_even")
"""
    query = _duckdb(tmp_path / "q", body)
    assert _run(query, _inputs(("lineitem",), {"lineitem": data})) == [
        (D("0.01"), D("-0.01"), D("0.00"))
    ]
    assert query.emission is not None
    assert "PIE-S2115" not in [
        d["code"] for d in json.loads(query.emission)["diagnostics"]
    ]


@pytest.mark.parametrize(
    ("declared", "factor", "argument", "expected"),
    (
        ("Int", "total(count()) / divisor", 1, "0.01"),
        ("Int", "divisor / total(count())", 1, "0.01"),
        ("Int | None", "total(count()) / coalesce(divisor, 1)", None, "0.01"),
        ("Int", "total(count()) / abs(divisor)", -1, "0.01"),
        ("Int", "total(count()) / nullif(divisor, 0)", 1, "0.01"),
        ("Decimal(5, 2)", "total(count()) / divisor", D("1.00"), "0.00"),
    ),
)
def test_a_parameter_keeps_its_division_kind_across_a_total(
    tmp_path: Path, declared: str, factor: str, argument: Any, expected: str
) -> None:
    data = [(1, 1, "1.00", "12.00", "0.06", "AIR")]
    body = f"""    from lineitem
    group by l_orderkey
    select r = round(max(l_quantity) / max(l_extendedprice) * max(l_discount) * ({factor}), 2)
"""
    query = _duckdb(tmp_path / "q", body, f"query q(divisor: {declared}):\n")
    rows = _run(
        query, _inputs(("lineitem",), {"lineitem": data}), {"divisor": argument}
    )
    assert rows == [(D(expected),)]
    assert query.emission is not None
    codes = [d["code"] for d in json.loads(query.emission)["diagnostics"]]
    assert ("PIE-S2115" in codes) == declared.startswith("Decimal")


def test_two_fractions_across_totals_still_round_separately(tmp_path: Path) -> None:
    data = [(1, 1, "1.00", "12.00", "0.06", "AIR")]
    body = """    from lineitem
    group by l_orderkey
    select:
        one = round(max(l_quantity) / max(l_extendedprice) * total(avg(l_discount)), 2)
        both = round(total(max(l_quantity)) / max(l_extendedprice) * avg(l_discount), 2)
        named = round(max(l_quantity) / price * max(l_discount) * (total(price) / price), 2)
        mixed = round(max(l_quantity) / price * max(l_discount) * (total(m) / m), 2)
        rem = round(max(l_quantity) / price * max(l_discount) * (total(r) / r), 2)
"""
    models = """model lineitem:
    amount = max(l_extendedprice)
    price = amount
    m = coalesce(count(), price)
    r = price % 13

"""
    query = _duckdb(tmp_path / "q", body, models=models)
    assert _run(query, _inputs(("lineitem",), {"lineitem": data})) == [
        (D(0), D(0), D(0), D(0), D(0))
    ]


@pytest.mark.parametrize(
    "value",
    (
        "lines.mean * (o_totalprice / 12)",
        "o_totalprice / 12 * abs(lines.mean)",
        "coalesce(lines.mean, 0) * (o_totalprice / 12)",
        "lines.mean * (order_total / 12)",
        "lines.mean * (top_price / 12)",
    ),
)
def test_two_fractions_beside_another_measure_still_round_separately(
    tmp_path: Path, value: str
) -> None:
    """Each fraction rounds first, whichever queries compute its values and what stands beside it."""

    models = """model orders:
    lines = lineitem on LineOrder(lines, orders)
    order_count = count()
    order_total = sum(o_totalprice)
    top_price = max(o_totalprice)

model lineitem:
    mean = avg(l_quantity)

"""
    # 0.06 times 1/12 is exactly half a cent. 1/12 at 12 places gives less.
    data = {
        "orders": [(1, 10, "1.00", "1995-01-05", "5-LOW")],
        "lineitem": [(1, 1, "0.06", "12.00", "0.06", "AIR")],
    }
    found = []
    for name, more in (("alone", ""), ("beside", "        order_count\n")):
        body = (
            "    from orders\n    group by o_orderkey, o_totalprice\n    select:\n"
            f"        r = round({value}, 2)\n{more}"
        )
        query = _duckdb(tmp_path / name, body, models=models)
        assert query.emission is not None
        document = json.loads(query.emission)
        assert [item["code"] for item in document["diagnostics"]] == ["PIE-S2115"]
        [row] = _run(query, _inputs(("orders", "lineitem"), data))
        found.append((row[0], document["columns"][0]["logical_type"]))
    assert found[0][0] == D("0.00")
    assert found[1] == found[0]


def test_a_rounded_average_beside_a_window_and_a_path_keeps_its_value(
    tmp_path: Path,
) -> None:
    models = """model orders:
    lines = lineitem on LineOrder(lines, orders)
    price = sum(o_totalprice)
    mean_price = avg(o_totalprice)

model lineitem:
    line_count = count()

"""
    data = {
        "orders": [
            (1, 10, "1.01", "1995-01-05", "5-LOW"),
            (2, 10, "2.00", "1995-01-05", "5-LOW"),
        ],
        "lineitem": [(1, i, "1.00", "12.00", "0.06", "AIR") for i in range(1, 4)],
    }
    for tables, more in (
        (("orders",), ""),
        (("orders", "lineitem"), "        lines.line_count\n"),
    ):
        body = (
            "    from orders\n    group by o_orderkey\n    select:\n        o_orderkey\n"
            "        r = round(mean_price, 2) * max(price) window()\n"
            f"{more}    order by o_orderkey\n"
        )
        query = _duckdb(tmp_path / tables[-1], body, models=models)
        rows = _run(query, _inputs(tables, {name: data[name] for name in tables}))
        assert [row[:2] for row in rows] == [(1, D("2.02")), (2, D("4.00"))]


@pytest.mark.parametrize(
    "value",
    (
        "2 / total(sum(o_orderkey), by o_custkey) if sum(o_orderkey) != 0 else None",
        "2 / sum(o_orderkey) if total(sum(o_orderkey), by o_custkey) != 0 else None",
        "total(2 / sum(o_orderkey), by o_custkey) if sum(o_orderkey) != 0 else None",
    ),
)
def test_a_guard_across_totals_only_divides_in_the_selected_arm(
    tmp_path: Path, value: str
) -> None:
    data = [(k, i, "1.00", "1995-01-05", "AIR") for i, k in [(1, 0), (2, 2)]]
    body = f"""    from orders
    group by o_custkey
    select:
        o_custkey
        result = {value}
    order by o_custkey
"""
    access = _inputs(("orders",), {"orders": data})
    assert _run(_totals(tmp_path / "q", body), access) == [(1, None), (2, 1)]
    with pytest.raises(execution.AttemptFailed) as failed:
        _run(_totals(tmp_path / "zero", body.replace("!=", "==")), access)
    assert failed.value.failure.detail == "int_division_by_zero"
