"""Ten reports with subtotals, of the kinds that decision support asks for: totals of channels, averages
of several levels, a rank within the parent, and the best rows of eight keys. The data has what makes
such a report wrong: a group whose key is None beside the total, a subtotal of one row, ties, a None
in a measure, a price of 0, and no row at all. Python says what the rows are."""

from __future__ import annotations

from collections.abc import Callable, Iterable
import json
from pathlib import Path
import sqlite3
from typing import Any

import pytest

import _pietto_cli_public as cli
import _pietto_sql_check_project as projects
from pietto.compiler import compile_all_sql

Row = tuple[Any, ...]
Record = dict[str, Any]
Data = dict[str, list[Row]]
Report = Callable[[Data], list[Row]]
DECLARATIONS = """\
shape Sale:
    id: Int
    channel: Text
    outlet: Text | None
    item_id: Int
    state: Text | None
    county: Text | None
    month: Int
    qty: Int | None
    price: Int | None
    profit: Int | None
    sale_key = unique(id)

shape Item:
    id: Int
    name: Text
    category: Text | None
    class: Text | None
    item_key = unique(id)

shape Return:
    sale_id: Int
    amount: Int
    loss: Int | None
    return_key = unique(sale_id)

source sales: Sale = {target}.table("sales")
source items: Item = {target}.table("items")
source returns: Return = {target}.table("returns")
"""
TABLES = {
    "sales": "id INTEGER, channel TEXT, outlet TEXT, item_id INTEGER, state TEXT, county TEXT, "
    "month INTEGER, qty INTEGER, price INTEGER, profit INTEGER",
    "items": "id INTEGER, name TEXT, category TEXT, class TEXT",
    "returns": "sale_id INTEGER, amount INTEGER, loss INTEGER",
}
DATA: Data = {
    "sales": [
        (1, "store", "s1", 1, "ON", "York", 1, 2, 10, 4),
        (2, "store", "s1", 2, "ON", "York", 1, 1, 10, 4),
        (3, "store", None, 1, "ON", None, 2, None, 7, 1),
        (4, "store", "s2", 3, None, None, 2, 5, None, None),
        (5, "web", None, 1, "QC", "Laval", 2, 3, 20, -6),
        (6, "web", "w1", 2, "QC", "Laval", 3, 4, 20, 9),
        (7, "web", "w1", 4, "QC", None, 3, 1, 0, 0),
        (8, "web", "w2", 5, "BC", "Delta", 3, 2, 20, 3),
        (9, "store", "s2", 5, "BC", "Delta", 4, 2, 5, 3),
        (10, "web", "w2", 6, None, "Delta", 4, 6, 15, 5),
    ],
    "items": [
        (1, "ale", "drinks", "beer"),
        (2, "stout", "drinks", "beer"),
        (3, "water", "drinks", None),
        (4, "soap", None, None),
        (5, "nail", "tools", "small"),
        (6, "saw", "tools", "large"),
    ],
    "returns": [(2, 10, 1), (4, 3, 2), (5, 5, None), (8, 20, 4)],
}
NOTHING: Data = {name: [] for name in TABLES}


def none_last(*values: Any) -> tuple[Any, ...]:
    return tuple((value is None, 0 if value is None else value) for value in values)


def records(data: Data, table: str) -> list[Record]:
    names = [column.split()[0] for column in TABLES[table].split(", ")]
    return [dict(zip(names, row, strict=True)) for row in data[table]]


def with_items(data: Data) -> list[Record]:
    items = {item["id"]: item for item in records(data, "items")}
    return [items[sale["item_id"]] | sale for sale in records(data, "sales")]


def rollup(
    rows: Iterable[Record], *keys: str
) -> list[tuple[Record, int, list[Record]]]:
    """Each group of each set: its keys, how the levels are numbered, and its rows."""
    rows, found = list(rows), []
    for size in range(len(keys), -1, -1):
        groups: dict[Row, list[Record]] = {} if size else {(): []}
        for row in rows:
            groups.setdefault(tuple(row[key] for key in keys[:size]), []).append(row)
        for values, members in groups.items():
            shown = dict(
                zip(keys, (*values, *[None] * (len(keys) - size)), strict=True)
            )
            found.append((shown, 2 ** (len(keys) - size) - 1, members))
    return found


def total(rows: Iterable[Record], name: str) -> int:
    return sum(row[name] for row in rows if row[name] is not None)


def mean(rows: Iterable[Record], name: str) -> float | None:
    values = [row[name] for row in rows if row[name] is not None]
    return round(sum(values) / len(values), 9) if values else None


def ranks(
    rows: list[Record], within: Callable[[Record], Row], by: str, sign: int
) -> None:
    """`place` of each row in its part by `by`, the smallest first for a sign of 1, None last."""
    for row in rows:
        own = none_last(row[by] if row[by] is None else sign * row[by])
        peers = [other for other in rows if within(other) == within(row)]
        row["place"] = 1 + sum(
            none_last(other[by] if other[by] is None else sign * other[by]) < own
            for other in peers
        )


def returned(data: Data) -> dict[int, Record]:
    return {row["sale_id"]: row for row in records(data, "returns")}


def channel_totals(data: Data) -> list[Row]:
    back = returned(data)
    sales = [
        sale | {"amount": back[sale["id"]]["amount"] if sale["id"] in back else None}
        for sale in records(data, "sales")
    ]
    rows = [
        (keys["channel"], keys["outlet"], level > 0)
        + tuple(total(members, name) for name in ("price", "amount", "profit"))
        for keys, level, members in rollup(sales, "channel", "outlet")
    ]
    return sorted(rows, key=lambda row: none_last(row[0], row[2], row[1]))


def averages_of_four_levels(data: Data) -> list[Row]:
    rows = [
        (
            *keys.values(),
            level,
            mean(members, "qty"),
            mean(members, "price"),
            len(members),
        )
        for keys, level, members in rollup(with_items(data), "name", "state", "county")
    ]
    return sorted(rows, key=lambda row: none_last(row[3], *row[:3]))


def smallest_averages(data: Data) -> list[Row]:
    rows = [
        (*keys.values(), level, mean(members, "qty"))
        for keys, level, members in rollup(
            with_items(data), "name", "category", "class"
        )
    ]
    return sorted(rows, key=lambda row: none_last(row[4], row[3], *row[:3]))[:7]


def states_of_items(data: Data) -> list[Row]:
    sales = [sale for sale in with_items(data) if sale["channel"] == "store"]
    rows = [
        (*keys.values(), level > 0, mean(members, "qty"), mean(members, "price"))
        for keys, level, members in rollup(sales, "name", "state")
    ]
    return sorted(rows, key=lambda row: none_last(row[0], row[2], row[1]))


def within_parent(
    sales: list[Record],
    keys: tuple[str, str],
    sign: int,
    value: Callable[[list[Record]], Any],
) -> list[Row]:
    rows = [
        shown
        | {
            "level": level,
            "parent": None if level else shown[keys[0]],
            "value": value(members),
        }
        for shown, level, members in rollup(sales, *keys)
    ]
    ranks(rows, lambda row: (row["level"], row["parent"]), "value", sign)
    order = ("parent", "place", *keys)
    rows.sort(
        key=lambda row: (-row["level"], none_last(*(row[name] for name in order)))
    )
    names = (*keys, "level", "parent", "value", "place")
    return [tuple(row[name] for name in names) for row in rows]


def margins_ranked(data: Data) -> list[Row]:
    def margin(rows: list[Record]) -> float | None:
        price = total(rows, "price")
        return round(total(rows, "profit") / price, 9) if price else None

    return within_parent(with_items(data), ("category", "class"), 1, margin)


def categories_ranked(data: Data) -> list[Row]:
    sales = [sale for sale in with_items(data) if sale["channel"] == "web"]
    price = lambda rows: total(rows, "price")  # noqa: E731
    return within_parent(sales, ("category", "class"), -1, price)


def best_states(data: Data) -> list[Row]:
    sales = [sale for sale in records(data, "sales") if sale["state"] is not None]
    states = [
        {
            "state": state,
            "gain": total((s for s in sales if s["state"] == state), "profit"),
        }
        for state in {sale["state"] for sale in sales}
    ]
    ranks(states, lambda _: (), "gain", -1)
    best = {row["state"] for row in states if row["place"] <= 2}
    sales = [sale for sale in sales if sale["state"] in best]
    profit = lambda rows: total(rows, "profit")  # noqa: E731
    return within_parent(sales, ("state", "county"), -1, profit)


def best_of_eight_keys(data: Data) -> list[Row]:
    names = (
        "category",
        "class",
        "name",
        "channel",
        "outlet",
        "state",
        "county",
        "month",
    )
    sales = [
        sale | {"worth": (sale["price"] or 0) * (sale["qty"] or 0)}
        for sale in with_items(data)
    ]
    rows = [
        keys | {"level": level, "value": total(members, "worth")}
        for keys, level, members in rollup(sales, *names)
    ]
    ranks(rows, lambda row: (row["level"] == 255, row["category"]), "value", -1)
    order = ("category", "place", "level", *names[1:])
    rows = [row for row in rows if row["place"] <= 4]
    rows.sort(key=lambda row: none_last(*(row[name] for name in order)))
    return [
        tuple(row[name] for name in (*names, "level", "value", "place")) for row in rows
    ]


def sales_and_returns(data: Data) -> list[Row]:
    back = returned(data)
    sales = [
        sale | {"place": "(none)" if sale["outlet"] is None else sale["outlet"]}
        for sale in records(data, "sales")
    ]
    rows = []
    for keys, _, members in rollup(sales, "channel", "place"):
        lines = [back[sale["id"]] for sale in members if sale["id"] in back]
        net = total(members, "profit") - total(lines, "loss")
        rows.append(
            (*keys.values(), total(members, "price"), total(lines, "amount"), net)
        )
    return sorted(rows, key=lambda row: none_last(*row[:2]))


def net_of_returns(data: Data) -> list[Row]:
    """The loss of a sale without a profit is in no sum: `profit - loss` is None there."""
    back = returned(data)
    rows = []
    for keys, level, members in rollup(records(data, "sales"), "channel", "outlet"):
        lines = [back[sale["id"]] for sale in members if sale["id"] in back]
        known = [sale for sale in members if sale["profit"] is not None]
        losses = [back[sale["id"]] for sale in known if sale["id"] in back]
        net = total(known, "profit") - total(losses, "loss")
        sums = (total(members, "price"), total(lines, "amount"), net)
        rows.append((*keys.values(), level > 0, *sums))
    return sorted(rows, key=lambda row: none_last(row[0], row[2], row[1]))


REPORTS: dict[Report, str] = {
    channel_totals: """\
query store_part:
    from sales
    left join returns on returns.sale_id == sales.id
    where channel == "store"
    group by outlet
    select:
        channel = "store"
        outlet
        sold = sum(price)
        returned = sum(amount)
        gain = sum(profit)

query web_part:
    from sales
    left join returns on returns.sale_id == sales.id
    where channel == "web"
    group by outlet
    select:
        channel = "web"
        outlet
        sold = sum(price)
        returned = sum(amount)
        gain = sum(profit)

query mail_part:
    from sales
    left join returns on returns.sale_id == sales.id
    where channel == "mail"
    group by outlet
    select:
        channel = "mail"
        outlet
        sold = sum(price)
        returned = sum(amount)
        gain = sum(profit)

table parts:
    union all store_part, web_part, mail_part

query q:
    from parts
    group by rollup(channel, outlet)
    select:
        channel
        outlet
        all_outlets = grouping(outlet)
        sold = sum(sold)
        returned = sum(returned)
        gain = sum(gain)
    order by channel, all_outlets, outlet
""",
    averages_of_four_levels: """\
query q:
    from sales
    inner join items on items.id == sales.item_id
    group by rollup(items.name, state, county)
    select:
        name = items.name
        state
        county
        level = grouping_id(items.name, state, county)
        mean_qty = avg(qty)
        mean_price = avg(price)
        n = count()
    order by level, name, state, county
""",
    smallest_averages: """\
query q:
    from sales
    inner join items on items.id == sales.item_id
    group by rollup(items.name, category, class)
    select:
        name = items.name
        category
        class
        level = grouping_id(items.name, category, class)
        mean_qty = avg(qty)
    order by mean_qty, level, name, category, class
    limit 7
""",
    states_of_items: """\
query q:
    from sales
    inner join items on items.id == sales.item_id
    where channel == "store"
    group by rollup(items.name, state)
    select:
        name = items.name
        state
        all_states = grouping(state)
        mean_qty = avg(qty)
        mean_price = avg(price)
    order by name, all_states, state
""",
    margins_ranked: """\
table levels:
    from sales
    inner join items on items.id == sales.item_id
    group by rollup(category, class)
    select:
        category
        class
        level = grouping_id(category, class)
        parent = category if not grouping(class) else None
        value = Float(sum(profit)) / Float(nullif(sum(price), 0))

query q:
    from levels
    select:
        category
        class
        level
        parent
        value
        place = rank() window(partition by level, parent order by value)
    order by level desc, parent, place, category, class
""",
    best_of_eight_keys: """\
table lines:
    from sales
    inner join items on items.id == sales.item_id
    select category, class, name = items.name, channel, outlet, state, county, month, worth = coalesce(price * qty, 0)

table levels:
    from lines
    group by rollup(category, class, name, channel, outlet, state, county, month)
    select:
        category
        class
        name
        channel
        outlet
        state
        county
        month
        level = grouping_id(category, class, name, channel, outlet, state, county, month)
        no_category = grouping(category)
        value = sum(worth)

table ranked:
    from levels
    select:
        category
        class
        name
        channel
        outlet
        state
        county
        month
        level
        no_category
        value
        place = rank() window(partition by no_category, category order by value desc)

query q:
    from ranked
    where place <= 4
    select category, class, name, channel, outlet, state, county, month, level, value, place
    order by category, place, level, class, name, channel, outlet, state, county, month
""",
    best_states: """\
table state_totals:
    from sales
    where state is not None
    group by state
    select state, gain = sum(profit)

table ranked_states:
    from state_totals
    select state, place = rank() window(order by gain desc)

table best:
    from ranked_states
    where place <= 2
    select state

table levels:
    from sales
    inner join best on best.state == sales.state
    group by rollup(sales.state, county)
    select:
        state = sales.state
        county
        level = grouping_id(sales.state, county)
        parent = sales.state if not grouping(county) else None
        gain = sum(profit)

query q:
    from levels
    select:
        state
        county
        level
        parent
        gain
        place = rank() window(partition by level, parent order by gain desc)
    order by level desc, parent, place, state, county
""",
    sales_and_returns: """\
table named:
    from sales
    select id, channel, place = coalesce(outlet, "(none)"), price, profit

table sold:
    from named
    group by channel, place
    select channel, place, sold = sum(price), gain = sum(profit)

table returned:
    from returns
    inner join named on named.id == returns.sale_id
    group by named.channel, named.place
    select channel = named.channel, place = named.place, amount = sum(returns.amount), loss = sum(returns.loss)

table both:
    from sold
    left join returned on returned.channel == sold.channel and returned.place == sold.place
    select channel = sold.channel, place = sold.place, sold = sold.sold, amount, net = gain - coalesce(loss, 0)

query q:
    from both
    group by rollup(channel, place)
    select:
        channel
        place
        sold = sum(sold)
        returned = sum(amount)
        gain = sum(net)
    order by channel, place
""",
    net_of_returns: """\
table lines:
    from sales
    left join returns on returns.sale_id == sales.id
    select:
        channel
        outlet
        price
        back = coalesce(amount, 0)
        net = profit - coalesce(loss, 0)

query q:
    from lines
    group by rollup(channel, outlet)
    select:
        channel
        outlet
        all_outlets = grouping(outlet)
        sold = sum(price)
        returned = sum(back)
        gain = sum(net)
    order by channel, all_outlets, outlet
""",
    categories_ranked: """\
table levels:
    from sales
    inner join items on items.id == sales.item_id
    where channel == "web"
    group by rollup(category, class)
    select:
        category
        class
        level = grouping_id(category, class)
        parent = category if not grouping(class) else None
        value = sum(price)

query q:
    from levels
    select:
        category
        class
        level
        parent
        value
        place = rank() window(partition by level, parent order by value desc)
    order by level desc, parent, place, category, class
""",
}


def sqlite_rows(statement: str, data: Data) -> list[Row]:
    database = sqlite3.connect(":memory:")
    for name, columns in TABLES.items():
        database.execute(f"CREATE TABLE {name} ({columns}) STRICT")
        marks = ", ".join("?" * len(columns.split(", ")))
        database.executemany(f"INSERT INTO {name} VALUES ({marks})", data[name])
    found = database.execute(statement).fetchall()
    database.close()
    return found


def duckdb_rows(statement: str, data: Data) -> list[Row]:
    """PostgreSQL's statement on DuckDB, which has the clause and the flags too."""
    duckdb = pytest.importorskip("duckdb")
    database = duckdb.connect()
    for name, columns in TABLES.items():
        database.execute(
            f"CREATE TABLE {name} ({columns.replace('INTEGER', 'BIGINT')})"
        )
        marks = ", ".join("?" * len(columns.split(", ")))
        for row in data[name]:
            database.execute(f"INSERT INTO {name} VALUES ({marks})", row)
    found = database.execute(statement.replace("pg_catalog.", "")).fetchall()
    database.close()
    return found


def plain(rows: Iterable[Row]) -> list[Row]:
    """The rows with every number as Python compares it, a mean or a quotient at nine places."""
    exact = (bool, int, str, type(None))
    return [
        tuple(
            value if isinstance(value, exact) else round(float(value), 9)
            for value in row
        )
        for row in rows
    ]


def emitted(directory: Path, target: str, report: str) -> str:
    result = cli.emit_sql(
        directory, DECLARATIONS.format(target=target) + "\n" + report, target
    )
    assert result.code == 0, result
    # `-- q` heads the statement of the query.
    return result.text.rpartition("-- q\n")[2].strip().removesuffix(";")


@pytest.mark.parametrize("data", [DATA, NOTHING], ids=["rows", "no row"])
@pytest.mark.parametrize("target", ["postgres", "sqlite"])
@pytest.mark.parametrize("report", REPORTS, ids=lambda report: report.__name__)
def test_a_report_has_its_rows_in_their_order(
    tmp_path: Path,
    report: Report,
    target: str,
    data: Data,
) -> None:
    run = {"postgres": duckdb_rows, "sqlite": sqlite_rows}[target]
    found = plain(run(emitted(tmp_path, target, REPORTS[report]), data))
    assert found == report(data)
    if data is DATA:
        assert len(found) > 3


@pytest.mark.parametrize("report", REPORTS, ids=lambda report: report.__name__)
def test_mysql_has_a_statement_for_a_report(tmp_path: Path, report: Report) -> None:
    assert "WITH ROLLUP" in emitted(tmp_path, "mysql", REPORTS[report])


def project_statement(directory: Path, target: str, report: str) -> str:
    text, sources = DECLARATIONS + "\n" + report, []
    for shape in DECLARATIONS.split("shape ")[1:]:
        name, _, body = shape.partition(":\n")
        table = f"{name.lower()}s"
        fields = [
            line.strip().split(": ") for line in body.split("\n\n")[0].splitlines()
        ]
        kinds = {
            field[0]: field[1].replace(" | None", "?")
            for field in fields
            if len(field) == 2
        }
        sources.append(projects.source(target, "main.pietto", table, kinds))
        connector = projects.CONNECTORS[target].format(table)
        text = text.replace(f'{{target}}.table("{table}")', connector)
    contract = projects.contract(target, *sources)
    outcome = compile_all_sql(
        projects.write(directory, {"main.pietto": text}, contract),
        kind="query",
        dialect=target,
        emission_contract="contract.json",
    )
    batch = json.loads(outcome.document)
    found = [item for item in batch["items"] or [] if item["owner"]["name"] == "q"]
    assert [item["document"]["status"] for item in found] == ["VERIFIED"], batch
    return found[0]["document"]["sql"].replace('"app".', "")


@pytest.mark.parametrize("target", ["postgres", "sqlite"])
@pytest.mark.parametrize("report", REPORTS, ids=lambda report: report.__name__)
def test_a_report_of_a_project_has_the_same_rows(
    tmp_path: Path, report: Report, target: str
) -> None:
    run = {"postgres": duckdb_rows, "sqlite": sqlite_rows}[target]
    statement = project_statement(tmp_path, target, REPORTS[report])
    for data in (DATA, NOTHING):
        assert plain(run(statement, data)) == report(data)


@pytest.mark.parametrize("target", ["mysql", "duckdb"])
@pytest.mark.parametrize("report", REPORTS, ids=lambda report: report.__name__)
def test_a_project_has_a_statement_for_a_report(
    tmp_path: Path, report: Report, target: str
) -> None:
    assert "ROLLUP" in project_statement(tmp_path, target, REPORTS[report])
