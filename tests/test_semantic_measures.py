"""What a query may read of a model (Q15) and where: names with two meanings, paths to many rows,
members in an authored JOIN, aggregates over the rows that a path repeats. Each refusal stands
beside the nearest query that checks, in a file and in a project."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from _pietto_sql_measures import MODELS, schema, write_project
from pietto.cli import main

MARK = "@"
BASE = schema("postgres")
BEFORE = BASE + MODELS + "query q:\n"
JOINED_LINES = "    left join l on LineOrder(l, orders)\n"

# name: (the query with MARK before the place of each refusal, its codes in a file and in a
# project, a part of its message, the nearest query that checks).
REFUSED: dict[str, tuple[str, str, str, str, str]] = {
    "a member of two inputs": (
        "    from orders\n    let o2 = orders\n    inner join o2 on o2.o_orderkey == orders.o_custkey\n"
        "    select:\n        n = @order_total\n",
        "PIE-S2905",
        "PIE-S2905",
        "orders.order_total or the member o2.order_total",
        "    from orders\n    let o2 = orders\n    inner join o2 on o2.o_orderkey == orders.o_custkey\n"
        "    select:\n        n = orders.order_total\n",
    ),
    "a path named as an input": (
        "    from orders\n    left join customer on OrderCustomer(orders, customer)\n"
        "    select:\n        o_orderkey\n        s = @customer.c_mktsegment\n",
        "PIE-S2905",
        "PIE-S2905",
        "the input customer or the path orders.customer",
        "    from orders\n    left join customer on OrderCustomer(orders, customer)\n"
        "    select:\n        o_orderkey\n        s = orders.customer.c_mktsegment\n",
    ),
    "a field of many rows in select": (
        "    from orders\n    select:\n        o_orderkey\n        q = @lines.l_quantity\n",
        "PIE-S2906",
        "PIE-S2906",
        "lines repeats orders rows",
        "    from orders\n    group by o_orderkey\n    select:\n        o_orderkey\n"
        "        q = sum(lines.l_quantity)\n",
    ),
    "a field of many rows in where": (
        '    from orders\n    where @lines.l_shipmode == "AIR"\n    select:\n        o_orderkey\n',
        "PIE-S2906",
        "PIE-S2906",
        "any(... for l in lines)",
        '    from orders\n    where any(l.l_shipmode == "AIR" for l in lines)\n'
        "    select:\n        o_orderkey\n",
    ),
    # A window gives each row a value: it adds the lines up and keeps a row of the query for each.
    "a field of many rows in a window": (
        "    from orders\n    select:\n        o_orderkey\n"
        "        q = sum(@lines.l_quantity) window(partition by o_custkey)\n",
        "PIE-S2906",
        "PIE-S2906",
        "lines repeats orders rows",
        "    from orders\n    group by o_orderkey\n    select:\n        o_orderkey\n"
        "        m = max(lines.l_quantity)\n"
        "        q = sum(max(lines.l_quantity)) window(order by o_orderkey)\n",
    ),
    "a member in on": (
        "    from orders\n    let l = lineitem\n    left join l on LineOrder(l, orders) "
        'and @orders.customer.c_mktsegment == "AUTO"\n    select:\n        o_orderkey\n',
        "PIE-S2909",
        "PIE-S2909",
        "orders.customer.c_mktsegment",
        "    from orders\n    let l = lineitem\n" + JOINED_LINES + "    where "
        'orders.customer.c_mktsegment == "AUTO"\n    select:\n        o_orderkey\n',
    ),
    "a path as a row of a relationship": (
        "    from orders\n    where OrderCustomer(orders, @customer)\n"
        "    select:\n        o_orderkey\n",
        "PIE-S2909",
        "PIE-S2909",
        "orders.customer is a path",
        "    from orders\n    where o_custkey == customer.c_custkey\n"
        "    select:\n        o_orderkey\n",
    ),
    "count() over rows that nobody wrote": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = @count()\n        q = sum(lines.l_quantity)\n",
        "PIE-S2381",
        "PIE-S2333",
        "read orders.order_count, a measure that counts each orders row once",
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        n = order_count\n        q = sum(lines.l_quantity)\n",
    ),
    "a plain aggregate over repeated rows": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        t = @sum(o_totalprice)\n        q = sum(lines.l_quantity)\n",
        "PIE-S2381",
        "PIE-S2333",
        "read orders.order_total, a measure that counts each orders row once",
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        t = sum(o_totalprice)\n",
    ),
    "a name of an any(...) that both rows have": (
        "    from orders\n    where any(x.o_orderkey == 1 and @o_custkey == 10 for x in orders)\n"
        "    select:\n        o_orderkey\n        customer.c_mktsegment\n",
        "PIE-S2102",
        "PIE-S2102",
        "write orders.o_custkey or x.o_custkey",
        "    from orders\n    where any(x.o_orderkey == 1 and x.o_custkey == 10 for x in orders)\n"
        "    select:\n        o_orderkey\n        customer.c_mktsegment\n",
    ),
    "a field that only a path has": (
        "    from orders\n    where @c_nationkey > 1\n    select:\n        o_orderkey\n"
        "        customer.c_mktsegment\n",
        "PIE-S2102",
        "PIE-S2102",
        "Unknown field: c_nationkey; write orders.customer.c_nationkey",
        "    from orders\n    where orders.customer.c_nationkey > 1\n    select:\n"
        "        o_orderkey\n        customer.c_mktsegment\n",
    ),
    # A window over the rows reads no output, with a path as without one.
    "an output over a path in a window": (
        "    from orders\n    select:\n        o_orderkey\n        customer.c_nationkey\n"
        "        m = max(@c_nationkey) window(partition by o_custkey)\n",
        "PIE-S2102",
        "PIE-S2102",
        "write orders.customer.c_nationkey",
        "    from orders\n    select:\n        o_orderkey\n        customer.c_nationkey\n"
        "        m = max(customer.c_nationkey) window(partition by o_custkey)\n",
    ),
    "a test of the group beside a path": (
        "    from orders\n    group by customer.c_mktsegment\n    select:\n"
        "        customer.c_mktsegment\n"
        "        a = @any(o.o_totalprice > 1 for o in group)\n",
        "PIE-S2334",
        "PIE-S2334",
        "any(... for o in group ...) over JOIN rows is not available yet",
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        a = any(o.o_totalprice > 1 for o in group)\n",
    ),
    "a chain of paths in any(...)": (
        "    from lineitem\n    where @any(l.l_quantity > 1 for l in order.lines)\n"
        "    select:\n        l_orderkey\n",
        "PIE-S2909",
        "PIE-S2909",
        "one path of an input, and order.lines goes on",
        "    from orders\n    where any(l.l_quantity > 1 for l in lines)\n"
        "    select:\n        o_orderkey\n",
    ),
    "a member of the row of any(...)": (
        "    from customer\n    let o = orders\n    inner join o on OrderCustomer(o, customer)\n"
        "    where any(@x.line_count > 1 for x in o.lines)\n    select:\n        c_custkey\n",
        "PIE-S2909",
        "PIE-S2909",
        "x.line_count is a member of its model",
        "    from customer\n    let o = orders\n    inner join o on OrderCustomer(o, customer)\n"
        "    where any(x.l_quantity > 1 for x in o.lines)\n    select:\n        c_custkey\n",
    ),
    "a measure in a let": (
        "    from orders\n    let t = @order_total\n    select:\n        o_orderkey\n"
        "        x = t\n",
        "PIE-S2308",
        "PIE-S2308",
        "Measure order_total: Aggregate sum() is not allowed in let binding",
        "    from orders\n    let t = order_month\n    select:\n        o_orderkey\n"
        "        x = t\n",
    ),
    "a measure in where": (
        "    from orders\n    where @order_total > 1\n    select:\n        o_orderkey\n",
        "PIE-S2308",
        "PIE-S2308",
        "not allowed in where clause",
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        order_total\n    having order_total > 1\n",
    ),
    "a measure in order by": (
        "    from orders\n    select:\n        o_orderkey\n        customer.c_mktsegment\n"
        "    order by @order_total\n",
        "PIE-S2308",
        "PIE-S2308",
        "Measure order_total: Aggregate sum() is not allowed in order by",
        "    from orders\n    select:\n        o_orderkey\n        customer.c_mktsegment\n"
        "    order by o_orderkey\n",
    ),
    "an aggregate in order by over JOIN rows": (
        "    from orders\n    left join customer on OrderCustomer(orders, customer)\n"
        "    select:\n        o_orderkey\n        c_mktsegment\n    order by o_orderkey, @sum(o_totalprice)\n",
        "PIE-S2308",
        "PIE-S2308",
        "Aggregate sum() is not allowed in order by",
        "    from orders\n    left join customer on OrderCustomer(orders, customer)\n"
        "    select:\n        o_orderkey\n        c_mktsegment\n    order by o_orderkey, o_totalprice\n",
    ),
    # A project says why the output of a group has no type where a test filters the rows, too.
    "an unknown function over groups behind any(...)": (
        "    from orders\n    where any(l.l_quantity > 1 for l in lines)\n    group by o_custkey\n"
        "    select:\n        o_custkey\n        order_count\n        x = @twice(o_custkey)\n",
        "PIE-S2103",
        "PIE-S2103",
        "Unknown function: twice",
        "    from orders\n    where any(l.l_quantity > 1 for l in lines)\n    group by o_custkey\n"
        "    select:\n        o_custkey\n        order_count\n        x = o_custkey * 2\n",
    ),
    "a let that is no key": (
        "    from orders\n    let yr = year(o_orderdate)\n    group by customer.c_mktsegment\n"
        "    select:\n        customer.c_mktsegment\n        y = @yr\n        n = order_count\n",
        "PIE-S2102",
        "PIE-S2102",
        "Unknown field: yr; yr is not a GROUP BY key",
        "    from orders\n    let yr = year(o_orderdate)\n"
        "    group by customer.c_mktsegment, yr\n"
        "    select:\n        customer.c_mktsegment\n        y = yr\n        n = order_count\n",
    ),
    # A `let` of a value stands in the place of neither the path nor the relation.
    "a relation, a path and a let of one name": (
        "    from orders\n    let customer = o_custkey\n"
        "    where @any(c.c_custkey == 2 for c in customer)\n    select:\n        o_orderkey\n",
        "PIE-S2905",
        "PIE-S2905",
        "customer can mean the path orders.customer or the relation customer",
        "    from orders\n    let customer = o_custkey\n"
        "    where any(c.c_custkey == 2 for c in orders.customer)\n    select:\n        o_orderkey\n",
    ),
    # With a read of a member as without one.
    "a let with the name of a field": (
        "    from orders\n    @let o_custkey = year(o_orderdate)\n    select:\n        o_orderkey\n"
        "        o_custkey\n        customer.c_mktsegment\n",
        "PIE-S2329",
        "PIE-S2329",
        "Let binding cannot shadow input field: o_custkey",
        "    from orders\n    let c_mktsegment = year(o_orderdate)\n    select:\n        o_orderkey\n"
        "        c_mktsegment\n        x = customer.c_mktsegment\n",
    ),
    "a let with the name of an input": (
        "    from orders\n    @let orders = o_custkey\n    select:\n        o_orderkey\n"
        "        x = orders.customer.c_mktsegment\n",
        "PIE-S2329",
        "PIE-S2329",
        "Let binding cannot shadow input relation: orders",
        "    from orders\n    let customer = o_custkey\n    select:\n        o_orderkey\n"
        "        x = orders.customer.c_mktsegment\n",
    ),
    "a name that no path has": (
        "    from orders\n    select:\n        o_orderkey\n        x = @customer.c_segment\n",
        "PIE-S2102",
        "PIE-S2102",
        "customer.c_segment",
        "    from orders\n    select:\n        o_orderkey\n        x = customer.c_mktsegment\n",
    ),
}


ACCEPTED = {
    # The way that PIE-S2905 names: the relation, though a path has its name.
    "a relation by a let in any(...)": (
        "    from orders\n    let c2 = customer\n"
        "    where any(c.c_custkey == o_custkey for c in c2)\n    select:\n        o_orderkey\n"
        "        customer.c_mktsegment\n"
    ),
    "a count over groups in a window": (
        "    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        q = sum(lines.l_quantity)\n"
        "        n = count() window(order by l_shipmode)\n"
    ),
    # An `on` reads no path, so `customer` is the input there.
    "an input with the name of a path in on": (
        "    from orders\n    left join customer on customer.c_custkey == o_custkey\n"
        "    select:\n        o_orderkey\n        c_mktsegment\n"
    ),
    "a let with the name of a path": (
        "    from orders\n    let customer = o_custkey\n    select:\n        o_orderkey\n"
        "        k = customer\n        x = customer.c_mktsegment\n        m = order_month\n"
        "        r = row_number() window(partition by customer.c_nationkey order by customer, o_orderkey)\n"
    ),
    "a let with the name of a member": (
        "    from orders\n    let order_count = 3\n    select:\n        o_orderkey\n"
        "        x = order_count\n"
    ),
    "outputs that compute over measures": (
        "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n"
        "        c = 1\n        k = order_total if order_count > 1 else None\n"
    ),
    "the rows of a path by its input": (
        "    from orders\n    where any(l.l_quantity > 2 for l in orders.lines)\n"
        "    select:\n        o_orderkey\n        customer.nation.n_name\n"
    ),
}


def _marked(query: str) -> tuple[str, tuple[int, int]]:
    lines = query.split("\n")
    [(number, line)] = [(i, line) for i, line in enumerate(lines) if MARK in line]
    return (
        query.replace(MARK, ""),
        (BEFORE.count("\n") + number + 1, line.index(MARK) + 1),
    )


def _file(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    query: str,
    before: str = BEFORE,
) -> list[tuple[str, int, int, str]]:
    path = tmp_path / "q.pietto"
    path.write_text(before + query, encoding="utf-8")
    main(["check", str(path), "--format", "json"])
    found = json.loads(capsys.readouterr().out)["diagnostics"]
    return [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in found
    ]


def _project(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    query: str,
    before: str = BEFORE,
) -> list[tuple[str, int, int, str]]:
    root = write_project(tmp_path / "p", "postgres", {"main.pietto": before + query})
    main(["check", "--project", str(root), "--format", "json"])
    found = json.loads(capsys.readouterr().out)["diagnostics"]
    return [
        (d["code"], d["location"]["line"], d["location"]["column"], d["message"])
        for d in found
    ]


# Each counts rows, and adds up nothing of them.
COUNTS = (
    "sum(1 for o in group if o.o_totalprice > 1)",
    "count(1 if o_totalprice > 1 else None)",
    "sum(1 if o_totalprice > 1 else 0)",
    "avg(1 if o_totalprice > 1 else 0)",
    "count(big)",
)


@pytest.mark.parametrize("count", COUNTS)
def test_a_count_of_the_query_takes_no_rows_that_a_path_repeats(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], count: str
) -> None:
    """`count()` is refused there, and these count the same rows."""

    let = "    let big = 1 if o_totalprice > 1 else None\n" if "big" in count else ""
    head = "    from orders\n" + let + "    group by {}\n    select:\n        {}\n"
    head += "        n = @" + count + "\n"
    keyed = head.format("lines.l_shipmode", "lines.l_shipmode")
    beside = head.format("o_custkey", "o_custkey") + "        q = {}\n"
    for marked in (keyed, beside.format("sum(lines.l_quantity)")):
        query, place = _marked(marked)
        for run, code in ((_file, "PIE-S2381"), (_project, "PIE-S2333")):
            [(found, line, column, message)] = run(tmp_path, capsys, query)
            assert (found, line, column) == (code, *place)
            assert "(...) counts the rows that the query names, and lines repeats" in (
                message
            )
    # A path to one row repeats nothing, and a test of the rows of a path counts these.
    one = beside.format("max(customer.c_nationkey)").replace("@", "")
    of_lines = beside.format("sum(lines.l_quantity)").replace("@", "")
    of_lines = of_lines.replace("o.o_totalprice", "o_totalprice")
    of_lines = of_lines.replace("o_totalprice", "lines.l_quantity")
    for query in (one, of_lines)[: 1 if count in (COUNTS[0], COUNTS[4]) else 2]:
        assert _file(tmp_path, capsys, query) == []
        assert _project(tmp_path, capsys, query) == []


# A dimension that adds up nothing of its row, by the aggregate that reads it.
COUNTED = {
    "a sum": "sum(flag)",
    "a count": "count(kept)",
    "a mean": "avg(flag)",
    "a generator": "sum(o.flag for o in group if o.o_totalprice > 1)",
    "a let": "sum(f)",
    "a let twice": "sum(f if o_orderkey > 2 else f)",
    "a dimension of dimensions": "sum(either)",
    "a dimension over a path": "sum(auto)",
    "a dimension of a path": "sum(customer.far)",
}


@pytest.mark.parametrize("name", COUNTED)
def test_a_dimension_of_constants_counts_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """The aggregate is the one of what the dimension computes."""

    before = _with(
        "orders",
        "flag = 1 if o_totalprice > 1 else 0",
        "kept = 1 if o_totalprice > 1 else None",
        "either = flag if o_orderkey > 2 else flag",
        'auto = 1 if customer.c_mktsegment == "AUTO" else 0',
        "price = o_totalprice if o_orderkey > 2 else 0",
    )
    before = before.replace(
        "model customer:\n",
        "model customer:\n    far = 1 if c_nationkey > 1 else 0\n",
    )
    before = before.replace(
        "model lineitem:\n",
        "model lineitem:\n    many = 1 if l_quantity > 2 else 0\n",
    )
    before += "query q:\n"
    let = "    let f = flag\n" if "let" in name else ""
    head = "    from orders\n" + let + "    group by {}\n    select:\n        {}\n"
    head += "        n = @" + COUNTED[name] + "\n"
    keyed = head.format("lines.l_shipmode", "lines.l_shipmode")
    beside = head.format("o_custkey", "o_custkey") + "        q = {}\n"
    lines = before.count("\n") - BEFORE.count("\n")
    for marked in (keyed, beside.format("sum(lines.l_quantity)")):
        query, (line, column) = _marked(marked)
        for run, code in ((_file, "PIE-S2381"), (_project, "PIE-S2333")):
            [(found, *place, message)] = run(tmp_path, capsys, query, before)
            assert (found, *place) == (code, line + lines, column)
            assert "(...) counts the rows that the query names, and lines repeats" in (
                message
            )
    # A path to one row repeats nothing, and a dimension of the many side counts its own rows.
    one = beside.format("max(customer.c_nationkey)").replace("@", "")
    of_lines = keyed.replace("@" + COUNTED[name], "sum(lines.many)")
    for query in (one, of_lines):
        assert _file(tmp_path, capsys, query, before) == []
        assert _project(tmp_path, capsys, query, before) == []
    # One that adds a value of its row is refused as that value is.
    [(code, *_, message)] = _file(
        tmp_path, capsys, keyed.replace("@" + COUNTED[name], "sum(price)"), before
    )
    assert (code, "counts the rows" in message) == ("PIE-S2381", False)


def test_a_count_of_the_rows_of_a_path_names_their_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A model of the query's input cannot hold the measure; the message names the one that can."""

    before = _with("orders", "flag = 1 if o_totalprice > 1 else 0")
    before = before.replace(
        "model customer:\n",
        "model customer:\n    bought = orders on bought.o_custkey == c_custkey\n",
    )
    lines = before.count("\n") + 1 - BEFORE.count("\n")
    head = "    from customer\n    group by c_custkey\n    select:\n        c_custkey\n"
    head += "        q = max(bought.lines.l_quantity)\n        n = "
    for count in ("sum(bought.flag)", "count(1 if bought.o_totalprice > 1 else None)"):
        query, (line, column) = _marked(head + "@" + count + "\n")
        for run, code in ((_file, "PIE-S2381"), (_project, "PIE-S2333")):
            found = run(tmp_path, capsys, query, before + "query q:\n")
            [(refused, *place, message)] = found
            assert (refused, *place) == (code, line + lines, column)
            assert "counts the rows of bought, and bought.lines repeats them" in message
            assert "in a model of orders and read it as bought.NAME" in message
    read = before.replace("model orders:\n", "model orders:\n    flags = sum(flag)\n")
    for run in (_file, _project):
        query = head + "bought.flags\n"
        assert run(tmp_path, capsys, query, read + "query q:\n") == []


def test_a_row_with_the_name_of_an_input_hides_all_of_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Whether the test is over a path or a relation, and with a member elsewhere or without."""

    head = "    from orders\n    where any(@{} > 1 for {} in {})\n    select:\n        o_orderkey\n"
    member = "        customer.c_mktsegment\n"
    for source, select in (("lines", ""), ("lineitem", ""), ("lineitem", member)):
        for run in (_file, _project):
            hidden, place = _marked(head.format("o_custkey", "orders", source) + select)
            [(code, *at, message)] = run(tmp_path, capsys, hidden)
            assert (code, *at) == ("PIE-S2102", *place)
            assert "field in ANY predicate: o_custkey" in message
            for name, row in (("l_linenumber", "orders"), ("o_custkey", "x")):
                read = head.format(name, row, source).replace(MARK, "") + select
                assert run(tmp_path, capsys, read) == []


def test_an_ambiguous_field_in_any_names_only_visible_inputs(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    query, place = _marked(
        "    let a = orders\n    let b = orders\n    from orders\n"
        "    left join a on a.o_orderkey == orders.o_orderkey\n"
        "    left join b on b.o_orderkey == orders.o_orderkey\n"
        "    where any(@o_custkey > 1 for orders in orders.lines)\n    select orders.o_orderkey\n"
    )
    for run in (_file, _project):
        [(code, *at, message)] = run(tmp_path, capsys, query)
        assert (code, *at) == ("PIE-S2102", *place)
        assert "write a.o_custkey or b.o_custkey" in message
        assert "orders.o_custkey" not in message


@pytest.mark.parametrize("name", REFUSED)
def test_a_file_refuses_the_read_where_it_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    marked, code, _, part, accepted = REFUSED[name]
    query, place = _marked(marked)
    [(found, line, column, message)] = _file(tmp_path, capsys, query)
    assert (found, line, column) == (code, *place)
    assert part in message
    assert _file(tmp_path, capsys, accepted) == []


@pytest.mark.parametrize("name", REFUSED)
def test_a_project_refuses_the_read_where_it_stands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    marked, _, code, part, accepted = REFUSED[name]
    query, place = _marked(marked)
    [(found, line, column, message)] = _project(tmp_path / "a", capsys, query)
    assert (found, line, column) == (code, *place)
    assert part in message
    assert _project(tmp_path / "b", capsys, accepted) == []


def test_a_test_of_a_path_gives_no_warning_about_a_join(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """PIE-S2383 names a JOIN to rewrite, and the author wrote none."""

    query = (
        '    from orders\n    where customer.c_mktsegment == "AUTO"\n'
        "    select:\n        o_orderkey\n"
    )
    assert _file(tmp_path, capsys, query) == []
    assert _project(tmp_path, capsys, query) == []


@pytest.mark.parametrize("name", ACCEPTED)
def test_a_name_that_no_member_changes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    assert _file(tmp_path, capsys, ACCEPTED[name]) == []
    assert _project(tmp_path, capsys, ACCEPTED[name]) == []


def _with(model: str, *members: str) -> str:
    """The models with `members` in `model`."""

    head = f"model {model}:\n"
    return BASE + MODELS.replace(head, head + "".join(f"    {m}\n" for m in members))


def test_a_member_with_an_error_is_reported_once_at_the_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    before = _with("orders", "wrong = nothing + 1") + "query q:\n"
    query = "    from orders\n    select:\n        o_orderkey\n        wrong\n"
    line = before[: before.index("wrong")].count("\n") + 1
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        assert found == [("PIE-S2102", line, 13, "Unknown field: nothing")]


def test_an_error_of_one_member_leaves_the_others_readable(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Also a call that no `def` takes, beside a member that tests the rows of a group."""
    rich = "rich = any(o.o_totalprice > 1 for o in group)"
    before = _with("orders", "wrong = Text()", rich) + "query q:\n"
    query = "    from orders\n    group by o_custkey\n    select:\n        o_custkey\n        rich\n"
    line = before[: before.index("wrong")].count("\n") + 1
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        assert [(code, at) for code, at, *_ in found] == [("PIE-S2104", line)]


def test_an_error_beside_the_read_of_a_refused_member_is_told(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    before = _with("orders", "wrong = nothing + 1") + "query q:\n"
    query = "    from orders\n    select:\n        x = wrong + 1\n        y = lower(o_orderkey)\n"
    line = before[: before.index("wrong")].count("\n") + 1
    last = (before + query).count("\n")
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        assert sorted((code, at) for code, at, *_ in found) == [
            ("PIE-S2102", line),
            ("PIE-S2104", last),
        ]


# Each reads the measure `wrong`, which adds up fields of many rows.
OVER_MANY = {
    "by a field": "    group by o_custkey\n    select:\n        o_custkey\n        wrong\n",
    "by the key": "    group by o_orderkey\n    select:\n        o_orderkey\n        wrong\n",
    "alone": "    select:\n        wrong\n",
    "in an expression": "    select:\n        x = wrong + 1\n        order_count\n",
    "beside the many side": "    select:\n        wrong\n        lines.line_count\n",
    "in having": (
        "    group by o_custkey\n    select:\n        o_custkey\n    having wrong > 1\n"
    ),
}


@pytest.mark.parametrize("name", OVER_MANY)
@pytest.mark.parametrize(
    ("total", "code"),
    [
        ("sum(lines.l_quantity)", "PIE-S2906"),
        ("sum(lines.l_quantity for o in group if o.o_orderkey > 1)", "PIE-S2315"),
    ],
)
def test_a_measure_over_many_rows_is_an_error_of_its_model_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, total: str, code: str
) -> None:
    """No plan of a query mends it, and none is told."""

    before = _with("orders", f"wrong = {total}") + "query q:\n"
    query = "    from orders\n" + OVER_MANY[name]
    line = before[: before.index("wrong")].count("\n") + 1
    for run in (_file, _project):
        found = run(tmp_path, capsys, query, before)
        assert [(told, at) for told, at, *_ in found] == [(code, line)]


# Queries whose measures have no plan: whether `orders` has its key and files have the form, and the
# refusal.
WITHOUT_A_PLAN = {
    "a measure without a key": (
        False,
        True,
        "PIE-S2907",
        "    from orders\n    group by lines.l_shipmode\n    select:\n"
        "        lines.l_shipmode\n        order_total\n"
        "        x = max(lines.l_linenumber) / 2\n",
    ),
    "a JOIN that no private relation has": (
        True,
        False,
        "PIE-S2909",
        "    let prev = orders\n    from orders\n"
        "    asof left join prev on prev.o_custkey == orders.o_custkey"
        " and orders.o_orderdate >= prev.o_orderdate\n"
        "    group by orders.lines.l_shipmode\n    select:\n"
        "        orders.lines.l_shipmode\n        orders.order_total\n"
        "        x = max(orders.lines.l_linenumber) / 2\n",
    ),
}


@pytest.mark.parametrize("name", WITHOUT_A_PLAN)
def test_a_query_without_a_plan_hides_no_error_of_a_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """The refusal of its measure stands beside a warning of the query, and goes beside an error of a
    model."""

    keyed, in_files, code, query = WITHOUT_A_PLAN[name]
    member = "wrong = nothing + 1"
    key = "    order_key = unique(o_orderkey)\n"
    day = key + "    day_key = unique(o_custkey, o_orderdate)\n"
    before = _with("orders", member).replace(key, day if keyed else "")
    line = before[: before.index("wrong")].count("\n") + 1
    right = before.replace(f"    {member}\n", "")
    for run in (_file, _project) if in_files else (_project,):
        found = run(tmp_path, capsys, query, right + "query q:\n")
        assert [told for told, *_ in found] == [code, "PIE-S2106"]
        found = run(tmp_path, capsys, query, before + "query q:\n")
        assert [(told, at) for told, at, *_ in found if told != "PIE-S2106"] == [
            ("PIE-S2102", line)
        ]


# Members that depend on themselves over paths, and the cycle.
CYCLES = {
    "two models": (
        ("orders", "wrong = customer.other"),
        (
            "customer",
            "orders = orders on orders.o_orderkey == c_custkey",
            "other = orders.wrong",
        ),
        "customer.other -> orders.wrong -> customer.other",
    ),
    "one model": (
        (
            "orders",
            "wrong = same.wrong",
            "same = orders on same.o_orderkey == orders.o_custkey",
        ),
        ("customer",),
        "orders.wrong -> orders.wrong",
    ),
    "measures": (
        ("orders", "wrong = customer.other + 1"),
        (
            "customer",
            "orders = orders on orders.o_custkey == c_custkey",
            "other = orders.wrong + 1",
        ),
        "customer.other -> orders.wrong -> customer.other",
    ),
}


@pytest.mark.parametrize("name", CYCLES)
def test_a_member_that_reads_itself_over_a_path_says_so(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """Not that it is large: a project finds the relation by another name after each path."""

    (own, *members), (other, *others), cycle = CYCLES[name]
    head = f"model {other}:\n"
    before = _with(own, *members)
    before = before.replace(head, head + "".join(f"    {m}\n" for m in others))
    query = "    from orders\n    select:\n        o_orderkey\n        wrong\n"
    for run in (_file, _project):
        [(code, *_, message)] = run(tmp_path, capsys, query, before + "query q:\n")
        assert code == "PIE-S2908"
        assert message.endswith(f"depends on itself: {cycle}")


def test_a_test_of_a_group_beside_an_error_of_another_member(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The model has the one error, and the test of its other member stays that of a group."""

    before = _with("lineitem", "large = any(l.l_quantity > 1 for l in group)")
    before = before.replace("model orders:\n", "model orders:\n    wrong = Text()\n")
    line = before[: before.index("wrong")].count("\n") + 1
    query = "query q:\n    from orders\n    select:\n        x = lines.large\n"
    for run in (_file, _project):
        found = run(tmp_path, capsys, query, before)
        assert [at for _, at, *_ in found] == [line]


KEYS_OF = "table ids:\n    from orders\n    select:\n        k = o_orderkey\n\n"


@pytest.mark.parametrize(
    ("member", "code", "project_only"),
    [
        ("wrong = any(x.l_quantity > 1 for x in lines)", "PIE-S2908", False),
        ("wrong = o_orderkey in ids", "PIE-S2908", True),
        ("wrong = exists ids", "PIE-S2908", True),
        (
            "wrong = customer on wrong.c_custkey == o_custkey"
            " and any(x.o_orderkey == 1 for x in orders)",
            "PIE-S2904",
            False,
        ),
    ],
)
def test_a_member_that_reads_a_relation_is_an_error_of_its_model(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    member: str,
    code: str,
    project_only: bool,
) -> None:
    """A query that reads it adds nothing, and crashes nothing."""

    before = _with("orders", member) + KEYS_OF
    read = "wrong.c_nationkey" if code == "PIE-S2904" else "wrong"
    query = f"query q:\n    from orders\n    select:\n        o_orderkey\n        x = {read}\n"
    line = before[: before.index("wrong")].count("\n") + 1
    assert [
        (found, at) for found, at, *_ in _project(tmp_path, capsys, query, before)
    ] == [(code, line)]
    if not project_only:
        found = _file(tmp_path, capsys, query, before)
        assert [(found, at) for found, at, *_ in found] == [(code, line)]


@pytest.mark.parametrize(
    ("path", "read"),
    [
        (
            "wrong = orders on wrong.o_orderkey == orders.wrong.o_custkey",
            "x = wrong.o_custkey",
        ),
        (
            "wrong = orders on wrong.lines.order.wrong.o_orderkey == orders.o_custkey",
            "x = wrong.o_custkey",
        ),
        (
            "wrong = lineitem on wrong.order.wrong.l_orderkey == o_orderkey",
            "x = any(w.l_quantity > 1 for w in wrong)",
        ),
        ("wrong = orders on wrong.o_orderkey == orders.urgent", "x = wrong.o_custkey"),
    ],
)
def test_a_path_whose_on_reads_a_member_is_an_error_of_its_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], path: str, read: str
) -> None:
    """A query that reads it ends: such a path would join itself without end."""

    before = _with("orders", path)
    query = (
        f"query q:\n    from orders\n    select:\n        o_orderkey\n        {read}\n"
    )
    line = before[: before.index("wrong")].count("\n") + 1
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        assert [(code, at) for code, at, *_ in found] == [("PIE-S2335", line)]


@pytest.mark.parametrize("on", ["wrong.nothing", "wrong.c_mktsegment"])
def test_an_error_in_an_on_is_told_at_no_test_over_the_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], on: str
) -> None:
    before = _with("orders", f"wrong = customer on {on} == o_custkey") + "query q:\n"
    line = before[: before.index("wrong")].count("\n") + 1
    test = "any(w.c_custkey > 1 for w in {})"
    queries = [
        f"    from orders\n    where {test.format(way)}\n    select o_orderkey\n"
        for way in ("wrong", "orders.wrong")
    ]
    queries.append(f"    from orders\n    select x = {test.format('wrong')}\n")
    for query in queries:
        for run in (_file, _project):
            found = run(tmp_path, capsys, query, before)
            assert [at for _, at, *_ in found] == [line]
            # What the author wrote in the test is his error.
            other = query.replace("w.c_custkey > 1", "w.missing > 1")
            found = run(tmp_path, capsys, other, before)
            assert sorted(at for _, at, *_ in found) == [
                line,
                (before + other[: other.index("w.missing")]).count("\n") + 1,
            ]


def test_the_row_of_a_table_function_keeps_its_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The relation of the path has a field of that name, which the author did not write."""

    query = (
        "    from generate_series(1, 4, 1) as c_nationkey\n"
        "    left join orders on orders.o_orderkey == c_nationkey\n    select:\n"
        "        k = c_nationkey\n        orders.customer.c_mktsegment\n"
    )
    assert _project(tmp_path, capsys, query) == []


def test_an_error_of_a_table_hides_behind_no_model_of_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    before = BASE + MODELS + "table t:\n    from orders\n    group by o_custkey\n"
    before += "    select:\n        o_custkey\n        order_count\n        w = sum(nothing)\n\n"
    before += "model t:\n    who = customer on who.c_custkey == t.w\n\nquery q:\n"
    query = "    from t\n    select:\n        o_custkey\n"
    line = before[: before.index("nothing")].count("\n") + 1
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        assert [(code, at) for code, at, *_ in found] == [("PIE-S2102", line)]


@pytest.mark.parametrize("read", ["lines", "order_total"])
def test_a_list_generator_reads_no_member(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], read: str
) -> None:
    query = "    from orders\n    select:\n        o_orderkey\n        x = "
    query += f"sum(l.l_quantity for l in orders.{read} if l.l_quantity > 1)\n"
    [(code, line, column, message)] = _project(tmp_path, capsys, query)
    assert (code, line) == ("PIE-S2909", (BEFORE + query).count("\n"))
    assert message.startswith(f"orders.{read} is no list of the row")


def test_a_share_stands_among_the_groups_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    before = _with("orders", "share = order_total / total(order_total)") + "query q:\n"
    groups = "    group by o_custkey\n    select:\n        o_custkey\n"
    accepted = f"    from orders\n{groups}        share\n"
    assert _file(tmp_path, capsys, accepted, before) == []
    assert _project(tmp_path, capsys, accepted, before) == []
    query = f"    from orders\n    where share > 0\n{groups}        order_total\n"
    line = before.count("\n") + 2
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        [(code, at, column, message)] = found
        assert (code, at, column) == ("PIE-S2909", line, 11)
        assert message.startswith("Measure share takes a total, which stands in")


# name: (the body of a data rule with MARK before the refusal, its codes, a part of the message).
RULES: dict[str, tuple[str, str, str, str]] = {
    "a field of many rows": (
        "    from orders\n    ensure @lines.l_quantity > 0\n",
        "PIE-S2906",
        "PIE-S2906",
        "lines repeats orders rows",
    ),
    "a field of many rows in where": (
        "    from orders\n    where @lines.l_quantity > 0\n    ensure o_totalprice > 0\n",
        "PIE-S2906",
        "PIE-S2906",
        "lines repeats orders rows",
    ),
    "a count over repeated rows": (
        "    from orders\n    group by lines.l_shipmode\n    ensure @count() > 1\n",
        "PIE-S2381",
        "PIE-S2333",
        "select orders.order_count, a measure that counts each orders row once, and test that"
        " output, or join",
    ),
    "a count over repeated rows that no measure has": (
        "    from orders\n    group by lines.l_shipmode\n"
        "    ensure @count(1 if o_totalprice > 60 else None) > 1\n",
        "PIE-S2381",
        "PIE-S2333",
        "define a measure with this aggregate in a model of orders, select it and test that"
        " output, or join",
    ),
    "a selected count over repeated rows": (
        "    from orders\n    group by lines.l_shipmode\n    select n = @count()\n"
        "    ensure n > 1\n",
        "PIE-S2381",
        "PIE-S2333",
        "read orders.order_count, a measure that counts each orders row once, or join",
    ),
    "a path as a value": (
        "    from orders\n    ensure @customer is not None\n",
        "PIE-S2909",
        "PIE-S2909",
        "orders.customer is a path",
    ),
    "a path as an output": (
        "    from orders\n    select c = @customer\n    ensure o_custkey > 0\n",
        "PIE-S2909",
        "PIE-S2909",
        "orders.customer is a path",
    ),
    # These end the analysis of the rule, so that no relation has rows.
    "a test with a condition": (
        "    from orders\n    ensure @any(l.l_quantity > 1 for l in lineitem if l.l_quantity > 2)\n",
        "PIE-S2334",
        "PIE-S2334",
        "any takes its test in the body",
    ),
    "a sum of a relation": (
        "    from orders\n    ensure sum(1 for l in @lineitem) > 1\n",
        "PIE-S2334",
        "PIE-S2334",
        "lineitem is the whole relation",
    ),
    "a test of a path after the groups": (
        "    from orders\n    group by o_custkey\n"
        "    ensure any(l.l_quantity > 1 for l in @orders.lines)\n",
        "PIE-S2808",
        "PIE-S2808",
        "reads orders.lines outside its groups",
    ),
    "a test of a path by its bare name after the groups": (
        "    from orders\n    ensure count() > 1 and any(l.l_quantity > 1 for l in @lines)\n",
        "PIE-S2808",
        "PIE-S2808",
        "reads lines outside its groups",
    ),
    "a measure that no output has": (
        "    from orders\n    ensure @order_count > 0\n",
        "PIE-S2808",
        "PIE-S2808",
        "reads order_count outside its groups",
    ),
    "a field selected beside a measure in the condition": (
        "    from orders\n    select o_custkey\n    ensure o_custkey > 0 and @order_count > 100\n",
        "PIE-S2808",
        "PIE-S2808",
        "reads order_count outside its groups",
    ),
    "a window selected beside a measure in the condition": (
        "    from orders\n    select k = row_number() window(order by o_orderkey)\n"
        "    ensure k > @order_count\n",
        "PIE-S2808",
        "PIE-S2808",
        "reads order_count outside its groups",
    ),
    "a field beside a measure of all rows": (
        "    from orders\n    select order_count\n    ensure @o_totalprice > 0\n",
        "PIE-S2808",
        "PIE-S2808",
        "reads o_totalprice outside its groups",
    ),
}


@pytest.mark.parametrize("name", RULES)
def test_a_data_rule_reads_members_as_a_query_does(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """One error for one read, and none at the models."""

    marked, in_file, in_project, part = RULES[name]
    before = BASE + MODELS + "check c1:\n"
    rule, (line, column) = _marked(marked)
    for run, code in ((_file, in_file), (_project, in_project)):
        [(found, at, start, message)] = run(tmp_path, capsys, rule, before)
        assert (found, at, start) == (code, line, column)
        assert part in message


@pytest.mark.parametrize(
    "read",
    [
        "order.customer.c_mktsegment",
        "lineitem.order.customer.c_mktsegment",
        "c_mktsegment",
    ],
)
@pytest.mark.parametrize("before", ["", "lineitem."])
def test_a_data_rule_reads_a_key_over_paths_by_each_of_its_names(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], before: str, read: str
) -> None:
    key = f"{before}order.customer.c_mktsegment"
    head = f"    from lineitem\n    group by {key}\n"
    for body in (
        f'    ensure {read} != "AUTO"\n',
        f'    select {key}, line_count\n    ensure {read} != "AUTO"\n',
        f'    ensure max({read}, "B") != "BUILD"\n',
        f'    select {key}, line_count\n    ensure max({read}, "B") != "BUILD"\n',
    ):
        for run in (_file, _project):
            rules = BASE + MODELS + "check c1:\n"
            assert run(tmp_path, capsys, head + body, rules) == [], (body, run)


@pytest.mark.parametrize(
    ("value", "refused"),
    [
        ("order.customer.c_mktsegment", False),
        ("lineitem.order.customer.c_mktsegment", False),
        ("concat(order.customer.c_mktsegment, l_shipmode)", True),
        ("l_shipmode", True),
        ('"AUTO"', True),
    ],
)
@pytest.mark.parametrize("select", ["", "    select line_count\n"])
@pytest.mark.parametrize(
    "test",
    [
        '@c_mktsegment != "AUTO"',
        # The row has a field of that name.
        "any(c.c_mktsegment == @c_mktsegment for c in customer)",
    ],
)
def test_a_let_of_another_value_hides_the_last_name_of_a_key(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    value: str,
    refused: bool,
    select: str,
    test: str,
) -> None:
    """In a `having` the name is the value of the `let`, which a condition over groups does not read."""
    marked = (
        f"    from lineitem\n    let c_mktsegment = {value}\n"
        f"    group by order.customer.c_mktsegment\n{select}"
        f"    ensure {test}\n"
    )
    rule, place = _marked(marked)
    for run in (_file, _project):
        found = run(tmp_path, capsys, rule, BASE + MODELS + "check c1:\n")
        assert [(code, *at) for code, *at, _ in found] == (
            [("PIE-S2808", *place)] if refused else []
        )


ONE_PATH = "    from customer\n    inner join lineitem on l_linenumber == c_custkey\n"
TWO_PATHS = (
    "    from lineitem\n    let l2 = lineitem\n"
    "    inner join l2 on l2.l_orderkey == lineitem.l_orderkey\n"
)


@pytest.mark.parametrize(
    ("inputs", "value", "key", "refused"),
    [
        (ONE_PATH, "order.o_custkey", "lineitem.order.o_custkey", False),
        (ONE_PATH, "lineitem.order.o_custkey", "order.o_custkey", False),
        (TWO_PATHS, "l2.order.o_custkey", "l2.order.o_custkey", False),
        (TWO_PATHS, "l2.order.o_custkey", "lineitem.order.o_custkey", True),
        (TWO_PATHS, "lineitem.order.o_custkey", "l2.order.o_custkey", True),
    ],
)
@pytest.mark.parametrize(
    "test", ["@o_custkey > 1", "any(o.o_custkey == @o_custkey for o in orders)"]
)
def test_a_let_of_a_path_is_the_key_over_that_path_of_the_same_input(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    inputs: str,
    value: str,
    key: str,
    refused: bool,
    test: str,
) -> None:
    """The name of the input can stand before one of the two alone, where no other input has the path."""
    marked = (
        f"{inputs}    let o_custkey = {value}\n    group by {key}\n    ensure {test}\n"
    )
    rule, place = _marked(marked)
    for run in (_file, _project):
        found = run(tmp_path, capsys, rule, BASE + MODELS + "check c1:\n")
        assert [(code, *at) for code, *at, _ in found] == (
            [("PIE-S2808", *place)] if refused else []
        )


@pytest.mark.parametrize("clause", ["where o_orderkey > 1", "select o_custkey"])
def test_another_rule_hides_no_measure_without_a_plan(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], clause: str
) -> None:
    """Such a clause of a rule adds a query to the analysis, whose errors are no errors of a text."""

    models = (BASE + MODELS).replace("    order_key = unique(o_orderkey)\n", "")
    other = f"check c2:\n    from orders\n    {clause}\n    ensure o_custkey > 1\n\n"
    for body in (
        "    select l_shipmode, t = @order.order_total\n    ensure t > 0\n",
        "    ensure max(@order.order_total, 1) > 0\n",
    ):
        rule, place = _marked("    from lineitem\n    group by l_shipmode\n" + body)
        moved = models.count("\n") + 1 - BEFORE.count("\n")
        for before, after in (("", ""), (other, ""), ("", "\n" + other)):
            line = place[0] + moved + before.count("\n")
            for run in (_file, _project):
                found = run(
                    tmp_path, capsys, rule + after, models + before + "check c1:\n"
                )
                [(code, at, column, message)] = found
                assert (code, at, column) == ("PIE-S2907", line, place[1])
                assert message.startswith(
                    "Measure order.order_total needs a unique key"
                )


@pytest.mark.parametrize(
    ("body", "code"),
    [
        (
            "    let a = o_orderkey\n    @let a = o_custkey\n    ensure a > 1\n",
            "PIE-S2604",
        ),
        ("    select a = @customer\n    ensure 1 > 0\n", "PIE-S2909"),
    ],
)
def test_an_error_of_a_rule_is_none_of_a_query_over_a_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], body: str, code: str
) -> None:
    query = (
        "    from orders\n    select o_orderkey, customer.c_mktsegment\n\ncheck c1:\n"
    )
    rule, (line, column) = _marked("    from orders\n" + body)
    for run in (_file, _project):
        [(found, *place, _)] = run(tmp_path, capsys, query + rule)
        assert (found, *place) == (code, line + query.count("\n"), column)


@pytest.mark.parametrize("source", ["lines", "orders.lines"])
@pytest.mark.parametrize("test", ["{}", "not {}", "{} or o_totalprice > 5"])
def test_a_data_rule_tests_the_rows_of_a_path(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], source: str, test: str
) -> None:
    before = BASE + MODELS + "check c1:\n"
    any_line = f"any(l.l_quantity > 1 for l in {source})"
    rule = f"    from orders\n    ensure {test.format(any_line)}\n"
    assert _file(tmp_path, capsys, rule, before) == []
    assert _project(tmp_path, capsys, rule, before) == []


def test_an_aggregate_that_no_query_takes_names_its_measure(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The query shows no aggregate at the place of the refusal."""

    before = _with("orders", "spent = hours(o_orderkey)", "work = sum(spent)")
    before += "query q:\n"
    query = "    from orders\n    select:\n        x = orders.work\n"
    line = (before + query).count("\n")
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        [(code, at, column, message)] = found
        assert (code, at, column) == ("PIE-S2315", line, 13)
        assert message.startswith(
            "Measure orders.work: Aggregate function sum takes a field, "
        )


def test_a_row_that_a_join_may_miss(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """`last` would take the value of a missing row, and nothing says which rows of `notes` are there."""

    latest = "latest = last(o_totalprice, order by o_orderdate, o_orderkey)"
    before = _with("orders", latest).replace(
        "model customer:\n",
        "model customer:\n    orders = orders on orders.o_custkey == c_custkey\n",
    )
    before += "query q:\n"
    query = (
        "    from customer\n    group by c_custkey\n    select:\n        c_custkey\n"
    )
    query += "        x = orders.latest\n"
    line = (before + query).count("\n")
    for found in (
        _file(tmp_path, capsys, query, before),
        _project(tmp_path, capsys, query, before),
    ):
        [(code, at, column, message)] = found
        assert (code, at, column) == ("PIE-S2909", line, 13)
        assert "one row of orders, which a JOIN of this query may miss" in message
    notes = (
        "shape Note:\n    n_orderkey: Int | None\n    n_text: Text | None\n\n"
        'source notes: Note = postgres.table("notes")\n\n'
        "model notes:\n    note_count = count()\n\n"
    )
    before = BASE + notes + "query q:\n"
    query = (
        "    from orders\n    left join notes on notes.n_orderkey == o_orderkey\n"
        "    group by o_orderkey\n    select:\n        o_orderkey\n        x = note_count\n"
    )
    [(code, at, column, message)] = _file(tmp_path, capsys, query, before)
    assert (code, at, column) == ("PIE-S2907", (before + query).count("\n"), 13)
    assert "no field of notes says whether its row is there" in message
    before = before.replace("n_text: Text | None", "n_text: Text")
    assert _file(tmp_path, capsys, query, before) == []


BODIES = {
    "a let of a relation": "    let j = orders\n    from customer\n"
    "    inner join j on j.o_custkey == c_custkey\n    select k = j.o_orderkey\n",
    "a let of a value": "    from orders\n    let kk = o_orderkey\n    group by kk\n"
    "    select k = kk, m = count()\n",
    "a relation let": "    let z:\n        from orders\n        select k = o_orderkey\n"
    "    from z\n    select k\n",
    "a union": "    union all ids, ids\n",
    "values": "    values(k: Int):\n        1\n        2\n",
    "a series": "    from generate_series(1, 4, 1) as s\n    select k = s\n",
    "a dimension": "    from orders\n    select k = twice\n",
    "a comparison": "    from customer\n    left join orders on orders.o_custkey == c_custkey\n"
    "    select k = orders.o_orderkey, there = not c_custkey > 0\n",
}


@pytest.mark.parametrize("name", BODIES)
def test_a_project_knows_the_columns_of_every_relation(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """`k` is None in no row of `t`, so it says whether a JOIN found the row."""

    before = _with("orders", "twice = o_orderkey * 2") + KEYS_OF
    before += f"table t:\n{BODIES[name]}\nmodel t:\n    n = count()\n\nquery q:\n"
    query = (
        "    from orders\n    left join t on t.k == o_orderkey\n    group by o_orderkey\n"
        "    select:\n        o_orderkey\n        x = t.n\n"
    )
    assert _project(tmp_path, capsys, query, before) == []
    maybe = before.replace("(k: Int)", "(k: Int | None)")
    if maybe != before:
        [(code, *_)] = _project(tmp_path, capsys, query, maybe)
        assert code == "PIE-S2907"


GAPS = {
    "a dimension": ("began", "gap = took"),
    "a let": ("began", "gap = g"),
    "a window": ("lag(ended, 1) window(order by id)", "gap = ended - {}"),
    "a calendar call": ("add_months(began, 1)", "gap = {} - began"),
    "a type of the file": ("began", "gap = named"),
}


@pytest.mark.parametrize("name", GAPS)
def test_a_sum_of_durations_behind_a_table_is_a_duration(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """Over no rows it is a Duration of 0, which a number is not."""

    value, shown = GAPS[name]
    before = (
        "type Gap = Duration\n\nshape Event:\n    id: Int\n    began: Timestamp\n"
        "    ended: Timestamp\n    named: Gap\n    event_key = unique(id)\n\n"
        'source event: Event = postgres.table("event")\n\n'
        "model event:\n    took = ended - began\n\n"
        "table t:\n    from event\n    let g = ended - began\n"
        f"    select:\n        id\n        {shown.format(value)}\n\n"
        "model t:\n    total_gap = sum(gap)\n\nquery q:\n"
    )
    query = "    from t\n    select:\n        total_gap\n"
    assert _file(tmp_path, capsys, query, before) == []
    assert _project(tmp_path, capsys, query, before) == []


def test_an_unknown_name_shows_no_import_that_the_module_has(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = "export source orders\nexport model orders\n" + BASE + MODELS
    module = 'from "base.pietto" import model orders as o\n\nquery q:\n    from o\n'
    module += "    select:\n        x = orders.customer.c_mktsegment\n"
    files = {"base.pietto": base, "main.pietto": module}
    root = write_project(tmp_path / "p", "postgres", files, "base.pietto")
    main(["check", "--project", str(root), "--format", "json"])
    [found] = json.loads(capsys.readouterr().out)["diagnostics"]
    assert (found["code"], found["suggestion"]) == ("PIE-S2102", None)
    assert found["message"] == (
        "Unknown field: orders.customer.c_mktsegment; orders has the name o here"
    )


@pytest.mark.parametrize("imported", ["", "source orders", "source orders as o"])
def test_an_unknown_name_shows_the_import_of_its_model(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], imported: str
) -> None:
    base = "export source orders\nexport model orders\n" + BASE + MODELS
    name = imported.split()[-1] if imported else "x"
    main_module = f'from "base.pietto" import {imported}\n' if imported else ""
    if not imported:
        main_module += (
            "shape X:\n    a: Int\n\n" + 'source x: X = postgres.table("x")\n\n'
        )
    main_module += f"query q:\n    from {name}\n    select:\n        a = order_month\n"
    files = {"base.pietto": base, "main.pietto": main_module}
    root = write_project(tmp_path / "p", "postgres", files, "base.pietto")
    main(["check", "--project", str(root), "--format", "json"])
    [found] = json.loads(capsys.readouterr().out)["diagnostics"]
    way = 'from "base.pietto" import model orders'
    way += " as o" if name == "o" else ""
    place = f" in place of {name}" if imported else ""
    assert found["code"] == "PIE-S2102"
    assert found["suggestion"] == way
    assert found["message"] == (
        "Unknown field: order_month; order_month is a member of model orders of base.pietto; "
        f"import that model{place}: {way}"
    )
