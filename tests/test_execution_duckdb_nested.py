"""Collected lists in DuckDB projects (docs/spec/duckdb-arrow-route-v1.md, "Collected
lists"): `collect`, `unnest` and lists of one row on the route `duckdb_arrow`. The
expected rows are those that docs/language.md states for every target."""

from __future__ import annotations

from datetime import date, datetime
from decimal import Decimal
import json
import math
from pathlib import Path
from typing import Any
from uuid import UUID

import pytest

from _pietto_execution_duckdb import checked
from _pietto_sql_duckdb import contract, source_entry, write

from pietto import execution

PARENT = (
    ("id", "Int", False),
    ("k", "Int", True),
    ("u", "UUID", False),
    ("g", "Float", True),
)
CHILD = (
    ("cid", "Int", False),
    ("pid", "Int", True),
    ("n", "Int", True),
    ("f", "Float", True),
    ("t", "Text", True),
    ("b", "Bool", True),
    ("m", "Decimal(38, 10)", True),
    ("d", "Date", True),
    ("at", "Timestamp", True),
    ("u", "UUID", False),
)
TABLES = {"parents": PARENT, "children": CHILD}


def _shape(name: str, fields: tuple[tuple[str, str, bool], ...], key: str) -> str:
    lines = [f"    {f}: {kind}{' | None' if none else ''}" for f, kind, none in fields]
    return "\n".join((f"shape {name}:", *lines, f"    a_key = unique({key})", ""))


HEADER = f"""{_shape("Parent", PARENT, "id")}
{_shape("Child", CHILD, "cid")}
source parents: Parent = duckdb.arrow("parents")
source children: Child = duckdb.arrow("children")
"""
# Each parent with its children, in the order of `order`.
LISTED = """query listed:
    let own:
        capture parents
        from children
        where children.pid == parents.k
        select {fields}
        order by {order}
    from parents
    select id, k, xs = collect own

"""
BIG = Decimal("1234567890123456789012345678.0123456789")
FIRST = datetime(2020, 1, 1, 0, 0, 0, 123456)


def _uuid(number: int) -> UUID:
    return UUID(int=number << 64 | number)


def _child(cid: int, pid: int | None, **values: Any) -> dict[str, Any]:
    names = [name for name, _kind, _none in CHILD]
    return dict.fromkeys(names) | {"cid": cid, "pid": pid, "u": _uuid(cid)} | values


# Parents 1 and 2 share a key, 3 has no child and 4 no key.
PARENTS = [
    {"id": number, "k": k, "u": _uuid(number)}
    for number, k in ((1, 10), (2, 10), (3, 20), (4, None))
]
CHILDREN = [
    _child(1, 10, n=5, f=-0.0, t="x\0é", b=True, m=BIG, d=date(1000, 1, 1), at=FIRST),
    _child(2, 10),
    _child(3, 10, n=5, f=0.0, t="", b=False, m=Decimal("-0.0000000001")),
    _child(4, None, n=9, b=True),
]


def _query(root: Path, body: str) -> execution.CompiledQuery:
    entries = [source_entry(name, fields) for name, fields in TABLES.items()]
    write(root, body, contract(*entries), HEADER)
    return checked(
        execution.compile_query(
            root,
            module="main.pietto",
            kind="query",
            name="result",
            dialect="duckdb",
            emission_contract="contract.json",
        )
    )


def _table(pa: Any, name: str, rows: list[dict[str, Any]]) -> Any:
    kinds = {
        "Int": pa.int64(),
        "Float": pa.float64(),
        "Text": pa.string(),
        "Bool": pa.bool_(),
        "Decimal(38, 10)": pa.decimal128(38, 10),
        "Date": pa.date32(),
        "Timestamp": pa.timestamp("us"),
        "UUID": pa.binary(16),
    }
    columns = {}
    for field, kind, _none in TABLES[name]:
        values = [row.get(field) for row in rows]
        if kind == "UUID":
            values = [value and value.bytes for value in values]
        columns[field] = pa.array(values, kinds[kind])
    return pa.table(columns)


def _result(
    query: execution.CompiledQuery,
    parents: list[dict[str, Any]] = PARENTS,
    children: list[dict[str, Any]] = CHILDREN,
    **arguments: Any,
) -> Any:
    """The delivered batches of one attempt as one table."""
    pa = pytest.importorskip("pyarrow")
    access = tuple(
        execution.DuckDBArrowInput(name, _table(pa, name, rows))
        for name, rows in (("parents", parents), ("children", children))
    )
    with execution.execute(
        query, route="duckdb_arrow", access=access, premise=None, **arguments
    ) as result:
        schema = pa.schema(result)
        batches = [pa.record_batch(batch) for batch in result]
    return pa.Table.from_batches(batches, schema=schema)


def _sql(query: execution.CompiledQuery) -> str:
    return json.loads(query.emission or "")["sql"]


def test_a_collected_let_returns_the_rows_and_arrow_types_of_postgres(tmp_path) -> None:
    pa = pytest.importorskip("pyarrow")
    fields = "cid, n, f, t, b, m, d, at, u"
    body = LISTED.format(fields=fields, order="n desc nulls first, cid")
    query = _query(tmp_path / "p", body.replace("query listed", "query result"))
    table = _result(query)
    child = [
        pa.field("cid", pa.int64(), False),
        pa.field("n", pa.int64()),
        pa.field("f", pa.float64()),
        pa.field("t", pa.string()),
        pa.field("b", pa.bool_()),
        pa.field("m", pa.decimal128(38, 10)),
        pa.field("d", pa.date32()),
        pa.field("at", pa.timestamp("us")),
        pa.field("u", pa.uuid(), False),
    ]
    item = pa.field("item", pa.struct(child), False)
    assert table.schema.field("xs") == pa.field("xs", pa.list_(item), False)
    table.validate(full=True)
    rows = {row["id"]: row["xs"] for row in table.to_pylist()}
    names = fields.split(", ")
    shared = [{name: CHILDREN[i][name] for name in names} for i in (1, 0, 2)]
    # A row of Nones stays, a repeated parent has the same rows, and no row is [].
    assert rows == {1: shared, 2: shared, 3: [], 4: []}
    signs = [math.copysign(1, row["f"]) for row in rows[1][1:]]
    assert signs == [-1, 1]


def test_a_closed_or_limited_let_and_repeated_rows(tmp_path) -> None:
    body = """query result:
    let first:
        capture parents
        from children
        where children.pid == parents.k
        select n, own = parents.id
        order by cid desc
        limit 2
    let every:
        from children
        where n is not None
        select n
        order by cid
    from parents
    select id, first = collect first, every = collect every
"""
    rows = _result(_query(tmp_path / "p", body)).to_pylist()
    every = [{"n": 5}, {"n": 5}, {"n": 9}]
    limited = {
        i: [{"n": 5, "own": i}, {"n": None, "own": i}] if i < 3 else []
        for i in (1, 2, 3, 4)
    }
    assert sorted(rows, key=lambda row: row["id"]) == [
        {"id": i, "first": limited[i], "every": every} for i in (1, 2, 3, 4)
    ]


@pytest.mark.parametrize("order", ["cid", "t, cid", "b desc nulls first, t, cid"])
def test_the_limit_of_a_let_keeps_the_sign_of_a_zero(tmp_path, order) -> None:
    # DuckDB finds the first rows of each parent with `arg_min` over structs of all their
    # columns, which gives 0.0 for a -0.0, or with a window, which keeps it. A column beside
    # each Float says where it is -0.0.
    body = LISTED.format(fields="f, t, cid", order=f"{order}\n        limit 3")
    query = _query(tmp_path / "p", body.replace("query listed", "query result"))
    children = [*CHILDREN[:3], _child(5, 20, f=-1.5), _child(6, 20, f=2.5)]
    rows = _result(query, children=children).to_pylist()
    found = [[repr(x["f"]) for x in row["xs"]] for row in rows]
    zeros = ["-0.0", "None", "0.0"]
    lists = sorted(map(sorted, [zeros, zeros, ["-1.5", "2.5"], []]))
    assert sorted(map(sorted, found)) == lists


@pytest.mark.parametrize(
    ("fields", "order"),
    (
        ("f, t, cid", "cid desc"),
        ("f, t, cid", "b desc nulls first, t, cid"),
        ("n, own = parents.id", "n nulls first"),
    ),
)
def test_a_parameter_limits_a_let_as_a_literal_does(tmp_path, fields, order) -> None:
    # DuckDB takes no parameter as the LIMIT of a query that reads an outer row.
    def lists(most: int, read: str, head: str, **given: Any) -> Any:
        body = LISTED.format(fields=fields, order=f"{order}\n        limit {read}")
        body = body.replace("query listed", f"query result{head}")
        rows = _result(_query(tmp_path / f"{most}{read}", body), **given).to_pylist()
        return sorted((row["id"], repr(row["xs"])) for row in rows)

    for most in (0, 1, 2, 3, 9):
        given = lists(most, "most", "(most: Int)", parameters={"most": most})
        assert given == lists(most, str(most), "")


SIGNED = [
    {"id": number, "k": k, "u": _uuid(number), "g": g}
    for number, k, g in ((1, 10, 0.0), (2, 10, -0.0), (3, 10, 1.5), (4, 20, -0.0))
]


@pytest.mark.parametrize("limit", ("", "\n        limit 2"), ids=("all", "limit"))
@pytest.mark.parametrize("unnested", (False, True), ids=("list", "unnest"))
def test_a_captured_float_keeps_the_sign_of_its_own_row(
    tmp_path, limit: str, unnested: bool
) -> None:
    # DuckDB joins the rows of a let back by the captured values, of which 0.0 and -0.0
    # are one: a parent got the zero of another one with the same key.
    fields = "cid, g = parents.g, f"
    body = LISTED.format(fields=fields, order=f"cid{limit}")
    if unnested:
        body += "query result:\n    from listed\n    let o = unnest(listed.xs)\n"
        body += "    cross join o\n    select id, o.cid, o.g\n"
    else:
        body = body.replace("query listed", "query result")
    children = [*CHILDREN[:3], _child(5, 20)]
    query = _query(tmp_path / "p", body)
    rows = _result(query, SIGNED, children).to_pylist()
    if not unnested:
        rows = [{"id": row["id"]} | x for row in rows for x in row["xs"]]
    found = sorted((row["id"], row["cid"], repr(row["g"])) for row in rows)
    own = {1: "0.0", 2: "-0.0", 3: "1.5"}
    cids = (1, 2) if limit else (1, 2, 3)
    expected = [(i, cid, own[i]) for i in own for cid in cids]
    assert found == [*expected, (4, 5, "-0.0")]
    # A condition reads the captured column itself, so an equality stays a hash join.
    on = LISTED.format(fields=fields, order="cid").replace("parents.k", "parents.g")
    on = on.replace("children.pid", "children.f").replace("listed", "result")
    assert '= "r"."c3")' in _sql(_query(tmp_path / "on", on))


FIRST_ROWS = {
    # The first row of each key, by a filter on a row number, in each place of a list.
    "flat": """query result:
    from children
    inner join parents on parents.id == 1
    select children.cid, children.f, children.t
    qualify row_number() window(partition by children.pid order by children.cid) <= 1
""",
    "a later filter": """query numbered:
    from children
    inner join parents on parents.id == 1
    select:
        children.cid
        children.f
        children.t
        place = row_number() window(partition by children.pid order by children.cid desc)

query result:
    from numbered
    where place == 1
    select cid, f, t
""",
    "the condition of a join": """query numbered:
    from children
    select:
        cid
        f
        t
        place = row_number() window(partition by pid order by cid)

query result:
    from parents
    inner join numbered on numbered.cid == parents.id and numbered.place < 2
    select cid = numbered.cid, f = numbered.f, t = numbered.t
""",
    "a closed let": """query result:
    let own:
        from children
        select cid, f, t
        qualify row_number() window(partition by pid order by cid) <= 1
        order by cid
    from parents
    where parents.id == 1
    select xs = collect own
""",
    "a query that a captured let reads": """query firsts:
    from children
    select cid, pid, f, t
    qualify row_number() window(partition by pid order by cid) <= 1

query result:
    let own:
        capture parents
        from firsts
        where firsts.pid == parents.k
        select firsts.cid, firsts.f, firsts.t
        order by cid
    from parents
    select xs = collect own
""",
}


@pytest.mark.parametrize("body", FIRST_ROWS.values(), ids=FIRST_ROWS)
def test_the_first_rows_of_a_partition_keep_the_sign_of_a_zero(tmp_path, body) -> None:
    # `arg_min` over structs of the columns gives 0.0 for a -0.0.
    children = [
        _child(1, 10, f=-0.0, t="a"),
        _child(2, 20, f=-0.0, t="b"),
        _child(3, None, f=0.0, t="c"),
    ]
    rows = _result(_query(tmp_path / "p", body), children=children).to_pylist()
    rows = [x for row in rows for x in row.get("xs", [row])]
    zeros = {(row["cid"], repr(row["f"])) for row in rows}
    assert {(1, "-0.0"), (2, "-0.0")} <= zeros <= {(1, "-0.0"), (2, "-0.0"), (3, "0.0")}


HELD = """query held:
    let own:
        {capture}
        from children
        where {where}
        select cid
        order by cid
    from parents
    select id, k, xs = collect own

"""
SHARED = HELD.format(capture="capture parents", where="children.pid == parents.k")
CLOSED = HELD.format(capture="", where="children.cid >= 0").replace("        \n", "")


@pytest.mark.parametrize(
    ("body", "parents"),
    (
        # Each of these held a copy of every child for each of 2,048 rows.
        (
            CLOSED
            + "query result:\n    from held\n    where id >= 0\n    select id, n = len(held.xs)\n",
            2048,
        ),
        (CLOSED.replace("query held", "query result"), 2048),
        (SHARED.replace("query held", "query result"), 2048),
        (
            SHARED + "query result:\n    from held\n    select id, n = len(held.xs)\n",
            2048,
        ),
        # One list that a JOIN repeats.
        (
            SHARED
            + "query result:\n    from children\n    inner join held on children.cid >= held.id"
            + "\n    where children.cid < 2048\n    select children.cid, held.xs\n",
            1,
        ),
        (
            SHARED
            + "query result(low: Int):\n    from held\n    let o = unnest(held.xs)\n"
            + "    inner join o on o.cid >= low\n    select held.id, o.cid, held.xs\n",
            1,
        ),
    ),
)
def test_lists_that_need_more_than_memory_bytes_fail_first(
    tmp_path, body: str, parents: int
) -> None:
    query = _query(tmp_path / "p", body)
    rows = [{"id": i, "k": 10, "u": _uuid(i)} for i in range(parents)]
    resources = execution.DuckDBArrowResources(memory_bytes=1 << 30, threads=1)
    limits = execution.ExecutionLimits(batch_rows=1)
    given: dict[str, Any] = {"parameters": {"low": 0}} if "low" in body else {}

    def run(count: int) -> Any:
        children = [{"cid": i, "pid": 10} for i in range(count)]
        return _result(
            query, rows, children, resources=resources, limits=limits, **given
        )

    with pytest.raises(execution.AttemptFailed) as failed:
        run(20_000)
    failure = failed.value.failure
    assert (failure.code, failure.detail) == ("PIE-R3003", "memory_limit_exceeded")
    assert run(20).num_rows >= min(parents, 20)


def test_a_chain_of_queries_that_collect_needs_little_memory(tmp_path) -> None:
    stages = 10
    body = "query kept0:\n    from parents\n    select id, k\n\n"
    for i in range(1, stages + 1):
        held = HELD.format(
            capture=f"capture kept{i - 1}", where=f"children.pid == kept{i - 1}.k"
        )
        body += held.replace("from parents", f"from kept{i - 1}").replace(
            "held", f"held{i}"
        )
        body += f"query kept{i}:\n    from held{i}\n    where len(held{i}.xs) >= 0\n    select id, k\n\n"
    last = body.rindex(f"query kept{stages}:")
    body = body[:last].replace(f"query held{stages}:", "query result:")
    query = _query(tmp_path / "p", body)
    parents = [{"id": i, "k": i % 20, "u": _uuid(i)} for i in range(20)]
    children = [{"cid": i, "pid": i % 20} for i in range(40)]
    resources = execution.DuckDBArrowResources(memory_bytes=1 << 30, threads=1)
    lists = _result(query, parents, children, resources=resources).column("xs")
    assert sorted(lists.to_pylist(), key=str) == sorted(
        ([{"cid": i}, {"cid": i + 20}] for i in range(20)), key=str
    )


# Each child beside every parent of its key, and the few that a later query keeps.
FEW = """query pairs:
    from children
    inner join parents on children.pid == parents.k
    select id = children.cid, k = parents.id, n = children.n

query few:
    from pairs
    inner join parents on parents.id == pairs.id
    where parents.id < 2
    select id = pairs.id, k = pairs.k, n = pairs.n

"""


def test_rows_that_a_later_query_leaves_out_take_no_memory(tmp_path) -> None:
    held = HELD.format(capture="capture few", where="children.cid == few.k")
    body = FEW + held.replace("from parents", "from few").replace("held", "result")
    query = _query(tmp_path / "p", body)
    parents = [{"id": i, "k": i % 5, "u": _uuid(i)} for i in range(20_000)]
    children = [{"cid": i, "pid": i % 5} for i in range(20_000)]
    resources = execution.DuckDBArrowResources(memory_bytes=1 << 30, threads=1)
    table = _result(query, parents, children, resources=resources)
    assert table.num_rows == 8_000


def test_a_list_that_a_later_query_only_tests_takes_no_memory_twice(tmp_path) -> None:
    pairs = FEW[: FEW.index("query few:")]
    first = HELD.format(capture="capture pairs", where="children.cid == pairs.k")
    first = first.replace("from parents", "from pairs")
    listed = """query listed:
    from held
    where len(held.xs) >= 0
    select id, k

query few:
    from listed
    inner join parents on parents.id == listed.id
    where parents.id < 5
    select id = listed.id, k = listed.k

"""
    last = HELD.format(capture="capture few", where="children.cid == few.id")
    last = last.replace("from parents", "from few").replace("held", "result")
    body = pairs + first + listed + last
    query = _query(tmp_path / "p", body)
    # 29 million pairs, each with a list. The bytes that no statement reads took 2 GiB.
    parents = [{"id": i, "k": i % 5, "u": _uuid(i)} for i in range(12_000)]
    children = [{"cid": i, "pid": i % 5} for i in range(12_000)]
    resources = execution.DuckDBArrowResources(memory_bytes=1 << 30, threads=1)
    table = _result(query, parents, children, resources=resources)
    assert table.num_rows == 12_000


@pytest.mark.parametrize(
    "body",
    (
        # The value of a parent that a later query leaves out, and of a child that the let does.
        """query priced:
    from parents
    select id, k, g, price = 1.0 / g

query named:
    from priced
    select id, k, g, price

query sold:
    from named
    where g > 0.0
    select id, k, price

query result:
    let own:
        capture sold
        from children
        where children.pid == sold.k and children.f < sold.price
        select cid
        order by cid
    from sold
    select id, xs = collect own
""",
        """query priced:
    from children
    select cid, pid, f, price = 1.0 / f

query named:
    from priced
    select cid, pid, f, price

query result:
    let own:
        capture parents
        from named
        where named.pid == parents.k and named.f > 0.0 and named.price < 9.0
        select cid
        order by cid
    from parents
    where parents.g > 0.0
    select id, xs = collect own
""",
    ),
    ids=("parent", "child"),
)
def test_a_value_that_fails_in_a_row_left_out_fails_no_list(tmp_path, body) -> None:
    parents = [{"id": i, "k": i % 5, "g": i % 4 / 2, "u": _uuid(i)} for i in range(20)]
    children = [{"cid": i, "pid": i % 5, "f": i % 3 / 2} for i in range(40)]
    resources = execution.DuckDBArrowResources(threads=1)
    query = _query(tmp_path / "p", body)
    assert _result(query, parents, children, resources=resources).num_rows == 15


def test_the_total_of_a_list_is_tested_only_after_the_tests_before_it(tmp_path) -> None:
    body = LISTED.format(fields="n", order="cid") + (
        "query result:\n    from listed\n"
        "    where k == 1 and sum(x.n for x in listed.xs) > 3\n    select id\n"
    )
    query = _query(tmp_path / "p", body)
    assert " THEN (CAST(coalesce(list_sum(" in json.loads(query.emission or "")["sql"]
    parents = [{"id": i, "k": i % 3 or None, "u": _uuid(i)} for i in range(9)]
    # The total of the lists of 2 leaves the range of an Int.
    children = [{"cid": i, "pid": i % 3, "n": 2 ** (31 * (i % 3))} for i in range(12)]
    kept = _result(query, parents, children).column("id").to_pylist()
    assert sorted(kept) == [1, 4, 7]
    children += [{"cid": i, "pid": 1, "n": 2**62} for i in (12, 13)]
    with pytest.raises(execution.AttemptFailed) as failed:
        _result(query, parents, children)
    assert failed.value.code == "PIE-R3003"


@pytest.mark.parametrize("limit", ("most", "2"), ids=("parameter", "literal"))
def test_a_limit_bounds_the_lists_that_memory_bytes_must_hold(tmp_path, limit) -> None:
    body = LISTED.format(fields="cid, t", order=f"cid\n        limit {limit}")
    head = "query result(most: Int)" if limit == "most" else "query result"
    query = _query(tmp_path / "p", body.replace("query listed", head))
    parents = [{"id": i, "k": 10, "u": _uuid(i)} for i in range(2048)]
    children = [{"cid": i, "pid": 10, "t": "abc"} for i in range(20_000)]
    resources = execution.DuckDBArrowResources(memory_bytes=1 << 30, threads=1)

    def run(most: int) -> Any:
        given: dict[str, Any] = (
            {"parameters": {"most": most}} if limit == "most" else {}
        )
        return _result(query, parents, children, resources=resources, **given)

    lists = run(2).column("xs").to_pylist()
    assert lists == [[{"cid": 0, "t": "abc"}, {"cid": 1, "t": "abc"}]] * 2048
    if limit == "most":
        with pytest.raises(execution.AttemptFailed) as failed:
            run(20_000)
        assert failed.value.failure.detail == "memory_limit_exceeded"


def test_a_field_of_an_inner_joins_equality_is_never_none(tmp_path) -> None:
    body = LISTED.format(fields="cid", order="cid") + (
        "query result:\n    from children\n    inner join listed on children.pid == listed.k\n"
        "    select cid, pid, k = listed.k, n, xs = listed.xs, next = listed.k + 1\n"
    )
    query = _query(tmp_path / "p", body)
    schema = _result(query).schema
    assert {field.name: field.nullable for field in schema} == {
        "cid": False,
        "pid": False,
        "k": False,
        "n": True,
        "xs": False,
        # The JOIN's proof holds in a computed value too.
        "next": False,
    }


def test_a_uuid_is_distinct_beside_a_list(tmp_path) -> None:
    body = LISTED.format(fields="cid", order="cid").replace("id, k", "id, u")
    body += "query result:\n    from listed\n    select distinct xs, u\n"
    # Parents 1 and 2 have one list and two UUIDs, and parent 5 has both of parent 1.
    table = _result(_query(tmp_path / "p", body), [*PARENTS, PARENTS[0] | {"id": 5}])
    found = sorted(
        (row["u"], [r["cid"] for r in row["xs"]]) for row in table.to_pylist()
    )
    assert found == [
        (_uuid(1), [1, 2, 3]),
        (_uuid(2), [1, 2, 3]),
        (_uuid(3), []),
        (_uuid(4), []),
    ]


OPERATIONS = """query joined:
    from children
    left join listed on children.cid == listed.id
    select cid, xs = listed.xs

query result:
    from joined
    select:
        cid
        n = len(joined.xs)
        s = sum(o.n for o in joined.xs)
        big = sum(o.n for o in joined.xs if o.n > 5)
        one = sum(1 for o in joined.xs if o.n is None)
        a = any(o.b for o in joined.xs)
"""


def test_lists_of_one_row_and_a_missing_list(tmp_path) -> None:
    body = LISTED.format(fields="n, b, t", order="cid") + OPERATIONS
    query = _query(tmp_path / "p", body)
    rows = _result(query, PARENTS[:1] + PARENTS[2:]).to_pylist()
    values = [[row[k] for k in ("n", "s", "big", "one", "a")] for row in rows]
    # Child 2 has no parent of its number, so no list; parent 3 has an empty one.
    assert dict(zip([row["cid"] for row in rows], values, strict=True)) == {
        1: [3, 10, 0, 1, True],
        2: [None] * 5,
        3: [0, 0, 0, 0, False],
        4: [0, 0, 0, 0, False],
    }
    # Only the fields that the statement reads are in its lists.
    assert "'n': " in _sql(query) and "'t': " not in _sql(query)


def test_a_let_reads_header_parameters(tmp_path) -> None:
    body = """query result(low: Int, other: UUID):
    let own:
        capture parents
        from children
        where children.pid == parents.k and children.cid >= low and children.u != other
        select cid, given = low
        order by cid
    from parents
    where parents.id < 4
    select id, n = low, xs = collect own
"""
    query = _query(tmp_path / "p", body)
    rows = _result(query, parameters={"low": 1, "other": _uuid(2)}).to_pylist()
    own = [{"cid": 1, "given": 1}, {"cid": 3, "given": 1}]
    assert sorted(rows, key=lambda row: row["id"]) == [
        {"id": 1, "n": 1, "xs": own},
        {"id": 2, "n": 1, "xs": own},
        {"id": 3, "n": 1, "xs": []},
    ]


def test_a_sum_past_signed_64_bits_fails(tmp_path) -> None:
    body = LISTED.format(fields="n", order="cid")
    body += (
        "query result:\n    from listed\n    select s = sum(o.n for o in listed.xs)\n"
    )
    children = [_child(i, 10, n=2**62) for i in (1, 2)]
    query = _query(tmp_path / "p", body)
    assert _result(query, children=children[:1]).to_pylist()[0] == {"s": 2**62}
    with pytest.raises(execution.AttemptFailed) as failed:
        _result(query, children=children)
    assert failed.value.failure.code == "PIE-R3003"


@pytest.mark.parametrize(
    ("join", "expected"),
    (
        ("cross join o", [(1, 1, 5), (1, 2, None), (1, 3, 5)]),
        ("inner join o on o.f == 0.0", [(1, 1, 5), (1, 3, 5)]),
        (
            "left join o on True",
            [(1, 1, 5), (1, 2, None), (1, 3, 5), (3, None, None), (4, None, None)],
        ),
        # The conditions choose rows, and a parent without one keeps one row of Nones.
        (
            "left join o on o.n is None",
            [(1, 2, None), (3, None, None), (4, None, None)],
        ),
        (
            "left join o on o.cid > listed.id + 1",
            [(1, 3, 5), (3, None, None), (4, None, None)],
        ),
        ("left join o on o.n > 5", [(1, None, None), (3, None, None), (4, None, None)]),
    ),
)
def test_unnest_reads_each_row_of_a_list(tmp_path, join: str, expected) -> None:
    body = (
        LISTED.format(fields="cid, n, f", order="cid desc")
        + f"""query result:
    from listed
    let o = unnest(listed.xs)
    {join}
    select id, o.cid, o.n
    order by id, o.cid
"""
    )
    rows = _result(_query(tmp_path / "p", body), PARENTS[:1] + PARENTS[2:]).to_pylist()
    assert [tuple(row.values()) for row in rows] == expected


@pytest.mark.parametrize(
    ("read", "found"),
    (
        (
            "let o = unnest(listed.xs)\n    inner join o on o.b and 100 / o.n > 8\n"
            "    select n = o.cid",
            1,
        ),
        (
            "let o = unnest(listed.xs)\n    left join o on o.b and 100 / o.n > 8\n"
            "    select n = o.cid",
            1,
        ),
        ("select n = any(o.b and 100 / o.n > 8 for o in listed.xs)", True),
        ("select n = sum(1 for o in listed.xs if o.b and 100 / o.n > 8)", 1),
    ),
)
def test_a_none_in_a_test_of_a_list_leaves_its_row_out_of_a_later_test(
    tmp_path, read: str, found: object
) -> None:
    body = LISTED.format(fields="cid, n, b", order="cid")
    body += f"query result:\n    from listed\n    {read}\n"
    query = _query(tmp_path / "p", body)
    children = [_child(2, 10, n=0), _child(3, 10, n=0, b=False)]
    good = [_child(1, 10, n=5, b=True), *children]
    assert _result(query, PARENTS[:1], good).to_pylist() == [{"n": found}]
    with pytest.raises(execution.AttemptFailed) as failed:
        _result(query, PARENTS[:1], [_child(1, 10, n=0, b=True), *children])
    assert failed.value.failure.code == "PIE-R3003"


@pytest.mark.parametrize(
    "read", ("group by xs\n    select xs, n = count()", "select distinct xs")
)
def test_two_lists_are_one_key_by_their_rows_in_order(tmp_path, read: str) -> None:
    body = LISTED.format(fields="f", order="cid")
    body += f"query result:\n    from listed\n    {read}\n"
    lists = [[-0.0], [0.0], [], [], [None], [1.0, 2.0], [2.0, 1.0]]
    parents = [{"id": i, "k": i, "u": _uuid(i)} for i in range(len(lists))]
    children = [
        _child(10 * i + j, i, f=value)
        for i, values in enumerate(lists)
        for j, value in enumerate(values)
    ]
    rows = _result(_query(tmp_path / "p", body), parents, children).to_pylist()
    found = {tuple(x["f"] for x in row["xs"]): row.get("n") for row in rows}
    counted = {(0.0,): 2, (): 2, (None,): 1, (1.0, 2.0): 1, (2.0, 1.0): 1}
    assert found == (counted if "count" in read else dict.fromkeys(counted))
    assert len(rows) == len(counted)


def test_limits_count_parents_as_rows_and_children_as_bytes(tmp_path) -> None:
    body = LISTED.format(fields="cid, t", order="cid").replace(
        "query listed", "query result"
    )
    query = _query(tmp_path / "p", body)
    parents = [{"id": i, "k": i, "u": _uuid(i)} for i in range(100)]
    children = [_child(i, i % 100, t="\U0001f600" * 100) for i in range(2000)]
    limits = execution.ExecutionLimits

    def failure(**values: Any) -> str | None:
        with pytest.raises(execution.AttemptFailed) as failed:
            _result(query, parents, children, limits=limits(**values))
        assert failed.value.failure.code == "PIE-R3004"
        return failed.value.failure.detail

    # 100 parents pass a bound of 100 rows with their 2,000 children, and the bounds of
    # postgres_rows, 64 parents of 16 children and 256 bytes, are not this route's.
    table = _result(query, parents, children, limits=limits(max_rows=100))
    assert sum(len(row["xs"]) for row in table.to_pylist()) == 2000
    assert failure(max_rows=99) == "resource_limit_exceeded"
    # The children alone are 800,000 bytes of Text.
    assert failure(batch_bytes=799_999) == "batch_limit_exceeded"
    assert failure(max_bytes=799_999, batch_bytes=799_999) is not None


@pytest.mark.parametrize(
    ("children", "code", "detail"),
    (
        ([_child(1, 10), _child(1, 10)], "PIE-R2007", "source_key_duplicate"),
        ([_child(1, 10) | {"cid": None}], "PIE-R1002", "source_null_found"),
    ),
)
def test_the_rules_of_a_lists_fields_are_checked(
    tmp_path, children, code, detail
) -> None:
    body = LISTED.format(fields="n", order="cid").replace(
        "query listed", "query result"
    )
    with pytest.raises((execution.AttemptFailed, execution.RequestRejected)) as failed:
        _result(_query(tmp_path / "p", body), children=children)
    assert (failed.value.failure.code, failed.value.failure.detail) == (code, detail)


def test_a_bundle_of_a_nested_query_returns_the_same_rows(tmp_path) -> None:
    body = LISTED.format(fields="cid, m, u", order="u desc, cid").replace(
        "query listed", "query result"
    )
    query = _query(tmp_path / "p", body)
    bundle = execution.export_bundle(query)
    loaded = execution.load_bundle(
        bundle.payload,
        expected_pin=bundle.pin,
        accepted_producer=bundle.producer,
        accepted_compatibility=bundle.compatibility,
    )
    assert _result(loaded).equals(_result(query))


def test_a_data_check_reads_lists_and_their_rows(tmp_path) -> None:
    pa = pytest.importorskip("pyarrow")
    pytest.importorskip("duckdb")
    body = LISTED.format(fields="cid, n", order="cid") + (
        "query counts:\n"
        "    from listed\n"
        "    select id, size = len(listed.xs), total = sum(x.n for x in listed.xs)\n\n"
        "check few_rows:\n    from counts\n    ensure size <= 2\n\n"
        "check numbers:\n    from listed\n    let own = unnest(listed.xs)\n"
        "    cross join own\n    select parent = listed.id, n = own.n\n"
        "    ensure n is not None\n"
    )
    entries = [source_entry(name, fields) for name, fields in TABLES.items()]
    write(tmp_path / "p", body, contract(*entries), HEADER)
    checks = execution.compile_checks(
        tmp_path / "p",
        module="main.pietto",
        dialect="duckdb",
        emission_contract="contract.json",
    )
    report = execution.check(
        checks,
        route="duckdb_arrow",
        access=tuple(
            execution.DuckDBArrowInput(name, _table(pa, name, rows))
            for name, rows in (("parents", PARENTS), ("children", CHILDREN))
        ),
        premise=None,
        samples=3,
    )
    found = {
        r.name: (r.violations, r.sample_columns, r.samples) for r in report.results
    }
    assert found["few_rows"] == (2, ("id", "size", "total"), ((1, 3, 10), (2, 3, 10)))
    assert found["numbers"] == (2, ("parent", "n"), ((1, None), (2, None)))


def test_the_lists_of_kept_parents_read_only_their_rows(tmp_path) -> None:
    body = LISTED.format(fields="cid", order="cid").replace("listed", "result")
    assert "IS NOT NULL" not in _sql(_query(tmp_path / "table", body))
    kept = "query kept:\n    from parents\n    where id != 3\n    select id, k\n\n"
    query = _query(tmp_path / "kept", kept + body.replace("parents", "kept"))
    # The equality implies the test, without which DuckDB lists every group of the children.
    assert '= "r"."e1") AND "r"."e1" IS NOT NULL) AS "x")' in _sql(query)
    rows = _result(query).sort_by("id").to_pylist()
    own = [{"cid": 1}, {"cid": 2}, {"cid": 3}]
    assert [(row["id"], row["xs"]) for row in rows] == [(1, own), (2, own), (4, [])]


def test_the_document_and_sql_of_a_nested_column(tmp_path) -> None:
    body = LISTED.format(fields="ID = cid, id = n", order="cid")
    query = _query(tmp_path / "p", body.replace("query listed", "query result"))
    document = json.loads(query.emission or "")
    # DuckDB takes `ID` and `id` for one key, so the keys are not the labels here.
    assert document["sql"] == (
        'SELECT "c0" AS "id", "c1" AS "k", (SELECT coalesce(list({\'f0\': "e0", '
        '\'f1\': "e1"} ORDER BY "e0" ASC NULLS LAST), []) FROM (SELECT "f10" AS '
        '"e0", "f12" AS "e1" FROM (SELECT "c4" AS "f10", "c6" AS "f12" FROM '
        'temp.main."pietto_arrow_1" AS "x" WHERE ("c5" = "r"."c1")) AS "x") AS "x") '
        'AS "xs" FROM temp.main."pietto_arrow_0" AS "r"'
    )
    column = document["columns"][2]
    assert column["nullable"] is False
    assert column["logical_type"]["kind"] == "collection"
    assert [
        (item["label"], item["logical_type"]["name"], item["nullable"])
        for item in column["logical_type"]["element"]
    ] == [("ID", "Int", False), ("id", "Int", True)]
    assert column["representation"]["carrier"] == "arrow_list_of_structs_v1"
    kinds = [field["storage"] for field in column["representation"]["fields"]]
    assert kinds == [{"kind": "arrow_int64"}] * 2
    names = _result(query).schema.field("xs").type.value_type
    assert [names.field(i).name for i in range(2)] == ["ID", "id"]
    # A row of a list still names the source field that its value comes from.
    query = _query(
        tmp_path / "flat",
        LISTED.format(fields="cid, n", order="cid")
        + "query result:\n    from listed\n    let own = unnest(listed.xs)\n"
        "    cross join own\n    select id = listed.id, n = own.n\n",
    )
    columns = json.loads(query.emission or "")["columns"]
    found = [column["correspondence"] for column in columns]
    assert [(c["source"]["name"], c["field"]) for c in found] == [
        ("parents", 0),
        ("children", 2),
    ]


@pytest.mark.parametrize("dialect", ("mysql", "sqlite"))
def test_the_other_targets_name_the_flat_way(tmp_path, dialect: str) -> None:
    header = HEADER.replace("duckdb.arrow", f"{dialect}.table")
    fields = {"parents": PARENT[:2], "children": CHILD[:3]}
    for name, kept in (("Parent", PARENT[2:]), ("Child", CHILD[3:])):
        for field, kind, none in kept:
            header = header.replace(
                f"    {field}: {kind}{' | None' if none else ''}\n", ""
            )
    storage = {"mysql": "my_bigint", "sqlite": "sqlite_integer"}[dialect]
    entries = []
    for name, kept in fields.items():
        entry = source_entry(name, kept, f"app_{name}")
        entry["relation"]["namespace"] = {"mysql": "app", "sqlite": "main"}[dialect]
        entry["scan"] = "relation_rows"
        for field in entry["fields"]:
            field["representation"]["storage"] = {"kind": storage}
        entries.append(entry)
    document = contract(*entries)
    document["target"] = {
        "family": dialect,
        "release": {"mysql": "8.4.13", "sqlite": "3.53.2"}[dialect],
    }
    body = LISTED.format(fields="n", order="cid").replace(
        "query listed", "query result"
    )
    write(tmp_path / "p", body, document, header)
    with pytest.raises(execution.CompileRejected) as refused:
        execution.compile_query(
            tmp_path / "p",
            module="main.pietto",
            kind="query",
            name="result",
            dialect=dialect,
            emission_contract="contract.json",
        )
    word = {"mysql": "collect_not_admitted", "sqlite": "query_shape_not_admitted"}
    text = str(refused.value)
    assert word[dialect] in text
    assert "join the rows and read them flat" in text


def test_a_list_holds_computed_values_that_say_whether_they_can_be_none(
    tmp_path,
) -> None:
    """`collect` takes a field that an operator computes. Before, it was PIE-S2803."""
    fields = "cid, twice = cid * 2, last = cid % 3, more = n + 1, odd = not (cid == 2)"
    listed = LISTED.format(fields=fields, order="cid")
    body = listed.replace("query listed:", "query result:").replace("k, xs", "xs")
    table = _result(_query(tmp_path / "p", body + "    order by id\n"))
    element = table.schema.field("xs").type.value_type
    assert {field.name: field.nullable for field in element} == {
        "cid": False,
        "twice": False,
        "last": False,
        "more": True,
        "odd": False,
    }
    children = [
        {"cid": 1, "twice": 2, "last": 1, "more": 6, "odd": True},
        {"cid": 2, "twice": 4, "last": 2, "more": None, "odd": False},
        {"cid": 3, "twice": 6, "last": 0, "more": 6, "odd": True},
    ]
    assert table.to_pydict() == {"id": [1, 2, 3, 4], "xs": [children, children, [], []]}


def test_a_result_says_of_a_computed_column_whether_it_can_be_none(tmp_path) -> None:
    body = (
        "def half(x: Float) -> Float: return x / 2.0\n"
        "def both(a: Bool, b: Bool) -> Bool: return a and b\n\n"
        "query result:\n    from parents\n    left join children on children.cid == parents.id\n"
        "    select:\n        id = parents.id\n        h = half(Float(parents.id))\n"
        "        big = both(parents.id > 1, parents.id % 7 != 0)\n"
        "        s = parents.k + 1\n"
        "        c = children.cid + 1\n    order by id\n"
    )
    query = _query(tmp_path / "p", body)
    names = {column.name: column.nullable for column in _result(query).schema}
    assert names == {**dict.fromkeys(("id", "h", "big"), False), "s": True, "c": True}
    assert _result(query).to_pydict() == {
        "id": [1, 2, 3, 4],
        "h": [0.5, 1.0, 1.5, 2.0],
        "big": [False, True, True, True],
        "s": [11, 11, 21, None],
        "c": [2, 3, 4, 5],
    }


# The children of each parent, from a query that JOINs or computes.
JOINED = """query joined:
    from children
    {how} join parents on parents.k == children.pid
    select:
        children.cid
        mate = parents.id
        twice = children.n * 2
        more = parents.id + 1

query result:
    let own:
        capture parents
        from joined
        where joined.cid == parents.id
        select mate, twice, more
        order by cid, mate
    from parents
    select id, xs = collect own
    order by id
"""


@pytest.mark.parametrize("how", ["inner", "left"])
def test_a_list_holds_the_rows_of_a_join(tmp_path, how: str) -> None:
    table = _result(_query(tmp_path / "p", JOINED.format(how=how)))
    element = table.schema.field("xs").type.value_type
    mate = how == "left"  # A child without a parent stands in the list with None.
    assert {field.name: field.nullable for field in element} == {
        "mate": mate,
        "twice": True,
        "more": mate,
    }
    pair = [
        {"mate": 1, "twice": 10, "more": 2},
        {"mate": 2, "twice": 10, "more": 3},
    ]
    unknown = [{**row, "twice": None} for row in pair]
    alone = [{"mate": None, "twice": 18, "more": None}] if mate else []
    assert table.to_pydict() == {"id": [1, 2, 3, 4], "xs": [pair, unknown, pair, alone]}


@pytest.mark.parametrize(
    ("before", "select", "expected"),
    [
        (
            "query rows:\n    from children\n    inner join parents on "
            "parents.id == children.cid\n    group by parents.k, children.b\n"
            "    select parents.k, children.b, n = count()\n\n",
            "b, n\n        order by k, b nulls first",
            [{"b": None, "n": 1}, {"b": True, "n": 1}],
        ),
        (
            "query rows:\n    from children\n    inner join parents on "
            "parents.id == children.cid\n    select parents.k, children.cid, "
            "r = row_number() window(order by children.cid desc)\n\n",
            "cid, r\n        order by cid",
            [{"cid": 1, "r": 4}, {"cid": 2, "r": 3}],
        ),
        (
            "query ids:\n    from parents\n    select k, v = id\n\n"
            "query numbers:\n    from children\n    select k = pid, v = n\n\n"
            "query rows:\n    union all:\n        from ids\n        from numbers\n\n",
            "v\n        order by v nulls first",
            [{"v": v} for v in (None, 1, 2, 5, 5)],
        ),
        (
            'query names:\n    values(cid: Int, t: Text):\n        1, "a"\n'
            '        3, "c"\n\nquery rows:\n    from children\n    left join names on '
            "names.cid == children.cid\n    select k = children.pid, names.t, "
            "children.cid\n\n",
            "t\n        order by cid",
            [{"t": "a"}, {"t": None}, {"t": "c"}],
        ),
        (
            "query pairs:\n    from children\n    inner join parents on "
            "parents.id == children.cid\n    select parents.k, children.cid\n\n"
            "table rows:\n    from pairs\n    where cid != 1\n"
            "    select k, cid, next = cid + 1\n\n",
            "cid, next\n        order by cid",
            [{"cid": 2, "next": 3}],
        ),
    ],
    ids=["group", "window", "union", "values", "chain"],
)
def test_a_list_holds_the_rows_of_any_relation(
    tmp_path, before: str, select: str, expected: list[dict[str, Any]]
) -> None:
    body = (
        f"{before}query result:\n    let own:\n        capture parents\n"
        f"        from rows\n        where rows.k == parents.k\n        select {select}\n"
        "    from parents\n    where id == 2\n    select id, xs = collect own\n"
    )
    assert _result(_query(tmp_path / "p", body)).to_pydict() == {
        "id": [2],
        "xs": [expected],
    }


def test_a_query_reads_a_list_of_joined_rows_and_collects_again(tmp_path) -> None:
    """Each list waits for the rows of the query before it."""
    listed = JOINED.format(how="left").replace("query result", "query listed")
    body = listed.replace("    order by id\n", "") + (
        "\nquery flat:\n    from listed\n    let x = unnest(listed.xs)\n"
        "    inner join x on x.twice is not None\n"
        "    select listed.id, x.mate, half = x.twice - 5\n\n"
        "query result:\n    let again:\n        capture parents\n        from flat\n"
        "        where flat.mate == parents.id\n        select id, half\n"
        "        order by id, half\n    from parents\n"
        "    select id, back = collect again\n    order by id\n"
    )
    halves = [{"id": 1, "half": 5}, {"id": 3, "half": 5}]
    assert _result(_query(tmp_path / "p", body)).to_pydict() == {
        "id": [1, 2, 3, 4],
        "back": [halves, halves, [], []],
    }
    sizes = listed.replace("    order by id\n", "") + (
        "\nquery result:\n    from listed\n    select:\n        id\n"
        "        n = len(listed.xs)\n"
        "        s = sum(x.more for x in listed.xs if x.mate is not None)\n"
        "    order by id\n"
    )
    assert _result(_query(tmp_path / "q", sizes)).to_pydict() == {
        "id": [1, 2, 3, 4],
        "n": [2, 2, 2, 1],
        "s": [5, 5, 5, 0],
    }


def test_the_first_rows_of_a_list_hold_a_computed_float(tmp_path) -> None:
    """DuckDB refuses a second read, by its name, of a value that can fail."""
    body = LISTED.format(
        fields="double = f * 2.0", order="f nulls first, cid\n        limit 2"
    ).replace("query listed:", "query result:")
    lists = _result(_query(tmp_path / "p", body)).to_pydict()["xs"]
    first = [row["double"] for row in lists[0]]
    assert first == [None, -0.0]
    assert math.copysign(1.0, first[1]) == -1.0


def test_a_computed_field_that_fails_fails_the_attempt(tmp_path) -> None:
    body = JOINED.format(how="inner").replace(
        "children.n * 2", "children.n + 9223372036854775807"
    )
    with pytest.raises(execution.AttemptFailed) as failed:
        _result(_query(tmp_path / "p", body))
    assert failed.value.failure.code == "PIE-R3003"
