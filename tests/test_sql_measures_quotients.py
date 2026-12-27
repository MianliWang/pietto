"""A quotient of measures is None where it divides by 0 (Q15): the SQL is that of the query that an
author writes with `nullif`, a test that rules 0 out keeps the text, and every other division fails
there. The rows run on the interpreter's SQLite."""

from __future__ import annotations

import json
import sqlite3
from contextlib import closing
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_measures as world
import _pietto_sql_sqlite as projects
from pietto.cli import main

FILE_TARGETS = ("postgres", "mysql", "sqlite")
DEFS = """def ratio(a: Int, b: Int) -> Int | None:
    return a / b

def per(a: Int, b: Int) -> Int | None:
    return a / b if b > 0 else None

"""
BASE = """    n = count()
    keys = sum(o_custkey)
    late = sum(1 if o_orderdate > "1995-01-01" else 0)
    half = keys / n
"""
N, KEYS = "count()", "sum(orders.o_custkey)"
LATE = 'sum(1 if orders.o_orderdate > "1995-01-01" else 0)'
HALF = f"({KEYS} / nullif({N}, 0))"
# Each measure, and what an author writes for it in a query.
NONE_AT_ZERO = {
    "a_count": ("keys / n", f"{KEYS} / nullif({N}, 0)"),
    "a_remainder": ("keys % n", f"{KEYS} % nullif({N}, 0)"),
    "a_sum": ("n / keys", f"{N} / nullif({KEYS}, 0)"),
    "an_aggregate": (
        "n / count(o_custkey)",
        f"{N} / nullif(count(orders.o_custkey), 0)",
    ),
    "a_measure_of_a_measure": ("half * 100", f"{HALF} * 100"),
    "two_quotients": ("n / half", f"{N} / nullif({HALF}, 0)"),
    "in_the_dividend": ("half / late", f"{HALF} / nullif({LATE}, 0)"),
    "a_difference": ("keys / (n - 1)", f"{KEYS} / nullif({N} - 1, 0)"),
    "a_def": ("ratio(keys, n)", f"{KEYS} / nullif({N}, 0)"),
    "a_value_in_its_place": (
        "coalesce(keys / n, 0)",
        f"coalesce({KEYS} / nullif({N}, 0), 0)",
    ),
    "a_test_of_another_measure": (
        "keys / n if late > 0 else None",
        f"{KEYS} / nullif({N}, 0) if {LATE} > 0 else None",
    ),
    "a_test_that_admits_zero": (
        "keys / n if n >= 0 else None",
        f"{KEYS} / nullif({N}, 0) if {N} >= 0 else None",
    ),
    "two_tests_that_rule_it_out_together": (
        "keys / n if n > 0 or n < 0 else None",
        f"{KEYS} / nullif({N}, 0) if {N} > 0 or {N} < 0 else None",
    ),
    "a_duration": (
        "microseconds(keys) / n",
        f"microseconds({KEYS}) / nullif({N}, 0)",
    ),
    "one_of_two_tests": (
        "keys / n if n > 0 or late > 0 else None",
        f"{KEYS} / nullif({N}, 0) if {N} > 0 or {LATE} > 0 else None",
    ),
    "a_test_of_both": (
        "None if n == 0 and late > 0 else keys / n",
        f"None if {N} == 0 and {LATE} > 0 else {KEYS} / nullif({N}, 0)",
    ),
    "the_other_branch": (
        "keys / n if n == 0 else half",
        f"{KEYS} / nullif({N}, 0) if {N} == 0 else {KEYS} / {N}",
    ),
    "inside_the_test": (
        "1 if keys / n > 2 else 0",
        f"1 if {KEYS} / nullif({N}, 0) > 2 else 0",
    ),
}
AS_WRITTEN = {
    "a_number": ("keys / 4", f"{KEYS} / 4"),
    "a_negative_number": ("keys / -4", f"{KEYS} / -4"),
    "nullif": ("keys / nullif(n, 0)", f"{KEYS} / nullif({N}, 0)"),
    "greater": ("keys / n if n > 0 else None", f"{KEYS} / {N} if {N} > 0 else None"),
    "not_equal": ("keys / n if n != 0 else 0", f"{KEYS} / {N} if {N} != 0 else 0"),
    "swapped": ("keys / n if 0 < n else None", f"{KEYS} / {N} if 0 < {N} else None"),
    "one_or_more": (
        "keys / n if 1 <= n else None",
        f"{KEYS} / {N} if 1 <= {N} else None",
    ),
    "from_one_on": (
        "keys / n if n >= 1 else None",
        f"{KEYS} / {N} if {N} >= 1 else None",
    ),
    "none_first": (
        "None if n == 0 else keys / n",
        f"None if {N} == 0 else {KEYS} / {N}",
    ),
    "not": (
        "keys / n if not (n == 0) else None",
        f"{KEYS} / {N} if not ({N} == 0) else None",
    ),
    "one_of_a_chain": (
        "keys / n if 0 < n < 100 else None",
        f"{KEYS} / {N} if 0 < {N} < 100 else None",
    ),
    "neither": (
        "None if n == 0 or late > 9 else keys / n",
        f"None if {N} == 0 or {LATE} > 9 else {KEYS} / {N}",
    ),
    "the_sign": (
        "keys / -n if n > 0 else None",
        f"{KEYS} / -{N} if {N} > 0 else None",
    ),
    "abs": (
        "keys / abs(n) if n != 0 else None",
        f"{KEYS} / abs({N}) if {N} != 0 else None",
    ),
    "the_test_of_a_conversion": (
        "Float(keys) / n if Float(n) > 0.5 else None",
        f"Float({KEYS}) / {N} if Float({N}) > 0.5 else None",
    ),
    "a_conversion": (
        "Float(keys) / Float(n) if n > 0 else None",
        f"Float({KEYS}) / Float({N}) if {N} > 0 else None",
    ),
    "a_def": ("per(keys, n)", f"{KEYS} / {N} if {N} > 0 else None"),
    "a_test_around_a_measure": (
        "half if n > 0 else 0",
        f"{KEYS} / {N} if {N} > 0 else 0",
    ),
    "in_an_aggregate": (
        "sum(1 if o_custkey / o_orderkey > 1 else 0)",
        "sum(1 if orders.o_custkey / orders.o_orderkey > 1 else 0)",
    ),
}


def _errors(document: dict[str, Any]) -> list[str]:
    return [d["message"] for d in document["diagnostics"] if d["severity"] == "error"]


def _sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    target: str,
    mode: str,
    text: str,
) -> str:
    if mode == "file":
        path = tmp_path / "query.pietto"
        path.write_text(text, encoding="utf-8")
        main(["emit-sql", str(path), "--dialect", target, "--format", "json"])
        document = json.loads(capsys.readouterr().out)
        assert _errors(document) == []
        return str(document["artifacts"][-1]["sql"])
    root = world.write_project(tmp_path / "p", target, {"main.pietto": text})
    main(
        ["emit-sql", "--project", str(root), "--module", "main.pietto"]
        + ["--kind", "query", "--name", "q", "--dialect", target]
        + ["--emission-contract", "contract.json", "--format", "json"]
    )
    document = json.loads(capsys.readouterr().out)
    assert (document["status"], _errors(document)) == ("VERIFIED", []), document
    return str(document["sql"])


@pytest.mark.parametrize(
    ("mode", "target"),
    [("file", target) for target in FILE_TARGETS]
    + [("project", target) for target in world.TARGETS],
)
@pytest.mark.parametrize(
    ("measure", "written"),
    [
        *(pytest.param(*pair, id=name) for name, pair in NONE_AT_ZERO.items()),
        *(pytest.param(*pair, id=f"as_{name}") for name, pair in AS_WRITTEN.items()),
    ],
)
def test_a_divisor_that_can_be_zero_gives_none(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    measure: str,
    written: str,
    mode: str,
    target: str,
) -> None:
    model = f"{DEFS}model orders:\n{BASE}    asked = {measure}\n\n"
    query = "query q:\n    from orders\n    group by orders.o_orderpriority\n"
    query += "    select:\n        orders.o_orderpriority\n        asked"
    head = world.schema(target)
    over = _sql(tmp_path, capsys, target, mode, f"{head}{model}{query}\n")
    alone = _sql(tmp_path, capsys, target, mode, f"{head}{query} = {written}\n")
    assert over == alone


WORLD = """shape Shop:
    id: Int
    city: Text
    shop_key = unique(id)

shape Sale:
    id: Int
    shop_id: Int
    amount: Int | None
    rate: Float
    sale_key = unique(id)

source shop: Shop = sqlite.table("shop")

source sale: Sale = sqlite.table("sale")

model shop:
    sales = sale on sales.shop_id == shop.id
    shops = count()

model sale:
    at = shop on sale.shop_id == at.id
    sold = count()
    total = sum(amount)
    per_sale = total / sold
    left = sold % total
    rate_sum = sum(rate)
    speed = total / rate_sum
    percent = per_sale * 100
    pace = seconds(total) / sold
    known = coalesce(per_sale, -1)
    each = sum(1 for s in group if s.amount / s.id > 1)
    share = total / amount_of_one
    amount_of_one = max(amount)
    whole = amount / id
    most = max(whole)

"""
SHOPS = [(1, "A"), (2, "B"), (3, "C"), (4, "D")]
SALES = [
    (0, 1, 7, 0.5),
    (1, 1, 2, 1.5),
    (2, 2, 5, 0.25),
    (3, 2, -5, -0.25),
    (4, 3, None, 0.0),
]


def _rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], query: str
) -> list[tuple[Any, ...]]:
    text = WORLD + "query q:\n" + query
    return _run(_sql(tmp_path, capsys, "sqlite", "file", text))


def _run(sql: str) -> list[tuple[Any, ...]]:
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE shop (id INTEGER, city TEXT)")
        connection.execute(
            "CREATE TABLE sale (id INTEGER, shop_id INTEGER, amount INTEGER, rate REAL)"
        )
        connection.executemany("INSERT INTO shop VALUES (?, ?)", SHOPS)
        connection.executemany("INSERT INTO sale VALUES (?, ?, ?, ?)", SALES)
        return connection.execute(sql).fetchall()


BY_CITY = "    from shop\n    group by city\n"
ANSWERS: dict[str, tuple[str, list[tuple[Any, ...]]]] = {
    # City D sells nothing, and the amounts of B add up to 0.
    "groups_without_a_row": (
        BY_CITY + "    select:\n        city\n        sales.per_sale\n"
        "        sales.left\n        sales.speed\n    order by city\n",
        [("A", 4, 2, 4.5), ("B", 0, None, None), ("C", 0, None, None)]
        + [("D", None, None, None)],
    ),
    "no_row_at_all": (
        "    from sale\n    where id > 90\n    select:\n        per_sale\n"
        "        percent\n        known\n        sold\n",
        [(None, None, -1, 0)],
    ),
    "a_value_that_is_none": (
        "    from sale\n    where shop_id == 3\n    select:\n        share\n",
        [(None,)],
    ),
    "beside_a_test_of_the_query": (
        BY_CITY
        + "    select city\n    having sales.per_sale >= 0\n    order by city\n",
        [("A",), ("B",), ("C",)],
    ),
    "a_duration": (
        BY_CITY + "    select:\n        city\n        sales.pace\n    order by city\n",
        [("A", 4_500_000), ("B", 0), ("C", 0), ("D", None)],
    ),
    "a_window": (
        BY_CITY + "    select:\n        city\n        place = rank() "
        "window(order by sales.per_sale desc nulls last)\n    order by city\n",
        [("A", 1), ("B", 2), ("C", 2), ("D", 4)],
    ),
    "a_test_that_the_query_writes": (
        BY_CITY + "    select:\n        city\n        mine = sales.total / sales.sold"
        " if sales.sold != 0 else None\n    order by city\n",
        [("A", 4), ("B", 0), ("C", 0), ("D", None)],
    ),
}


@pytest.mark.parametrize("name", ANSWERS)
def test_the_rows_of_a_quotient_of_measures(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    query, expected = ANSWERS[name]
    assert _rows(tmp_path, capsys, query) == expected


def test_a_condition_of_a_request_leaves_the_group_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sale = (("id", "Int", False), ("shop_id", "Int", False))
    sale += (("amount", "Int", True), ("rate", "Float", False))
    contract = projects.contract(
        projects.source_entry("shop", (("id", "Int", False), ("city", "Text", False))),
        projects.source_entry("sale", sale),
    )
    module = "export model shop\n\n" + WORLD
    root = projects.write(tmp_path / "p", "", contract, header=module)
    request = {
        "format": "pietto.request.v1",
        "module": "main.pietto",
        "model": "shop",
        "dimensions": ["city"],
        "measures": ["mean = sales.per_sale", "sales.known"],
    }
    found = []
    for having in ([], ["sales.per_sale >= 0"]):
        path = tmp_path / "ask.json"
        path.write_text(json.dumps(request | {"having": having}), encoding="utf-8")
        main(
            ["emit-sql", "--project", str(root), "--request", str(path)]
            + ["--dialect", "sqlite", "--emission-contract", "contract.json"]
            + ["--format", "json"]
        )
        document = json.loads(capsys.readouterr().out)
        assert document["status"] == "VERIFIED", document
        found.append(sorted(_run(document["sql"])))
    rows = [("A", 4, 4), ("B", 0, 0), ("C", 0, 0), ("D", None, -1)]
    assert found == [rows, rows[:3]]


@pytest.mark.parametrize(
    "query",
    [
        # The sales 0 and 1 divide by the id of each.
        pytest.param("    from sale\n    select each\n", id="in_an_aggregate"),
        pytest.param("    from sale\n    select most\n", id="in_its_dimension"),
        pytest.param("    from sale\n    select whole\n", id="in_a_dimension"),
        pytest.param(
            BY_CITY + "    select city, x = sales.total / sales.sold\n",
            id="of_the_query",
        ),
        pytest.param(
            "    from sale\n    where id > 90\n    select x = count(amount) / count()\n",
            id="without_a_measure",
        ),
    ],
)
def test_every_other_division_fails_at_zero(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], query: str
) -> None:
    with pytest.raises(sqlite3.OperationalError, match="Pietto Int division by zero"):
        _rows(tmp_path, capsys, query)
