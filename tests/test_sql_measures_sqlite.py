"""The rows of merged measure plans on SQLite (Q15): each measure is computed over the rows of its
own relation, in a WITH relation of its own, and joined on the group keys. The statements run on
the interpreter's SQLite, and the expected rows are written out."""

from __future__ import annotations

import json
import sqlite3
from contextlib import closing
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_measures as world
import _pietto_sql_sqlite as files
from pietto.cli import main
from pietto.compiler import compile_request

NATION = "    let n_name = customer.nation.n_name\n"
QUERIES = {
    "m03": (
        f"    from orders\n{NATION}    group by n_name\n    select:\n        n_name\n"
        "        orders = order_count\n        order_total\n"
        "        line_quantity = lines.line_quantity\n    order by n_name\n"
    ),
    "by_ship_mode": (
        "    from orders\n    let mode = lines.l_shipmode\n    group by mode\n    select:\n"
        "        mode\n        order_total\n        line_quantity = lines.line_quantity\n"
        "    order by mode\n"
    ),
    "air_orders": (
        f'    from orders\n{NATION}    where any(l.l_shipmode == "AIR" for l in lines)\n'
        "    group by n_name\n    select:\n        n_name\n        orders = order_count\n"
        "        line_quantity = lines.line_quantity\n    order by n_name\n"
    ),
    # No measure of the orders: a relation of its own holds the groups.
    "spine": (
        f"    from orders\n{NATION}    group by n_name\n    select:\n        n_name\n"
        "        lines.line_count\n        lines.line_quantity\n    order by n_name\n"
    ),
    # The key that tells the orders apart is a GROUP BY key itself.
    "own_key": (
        "    from orders\n    group by o_orderkey, lines.l_shipmode\n    select:\n"
        "        o_orderkey\n        lines.l_shipmode\n        order_total\n"
        "        lines.line_quantity\n    order by o_orderkey, l_shipmode\n"
    ),
    "one_row": (
        "    from orders\n    select:\n        order_total\n        lines.line_quantity\n"
    ),
}
# Amounts in hundredths.
ROWS: dict[str, list[tuple[Any, ...]]] = {
    "m03": [
        ("ALGERIA", 2, 15000, 600),
        ("BRAZIL", 1, 7000, 500),
        ("FRANCE", 2, 5000, 1100),
        (None, 2, 1500, 0),
    ],
    "by_ship_mode": [
        ("AIR", 20000, 1300),
        ("RAIL", 15000, 500),
        ("SHIP", 3000, 400),
        (None, 3500, 0),
    ],
    "air_orders": [("ALGERIA", 1, 300), ("BRAZIL", 1, 500), ("FRANCE", 1, 1100)],
    "spine": [
        ("ALGERIA", 3, 600),
        ("BRAZIL", 1, 500),
        ("FRANCE", 2, 1100),
        (None, 0, 0),
    ],
    "own_key": [
        (1, "AIR", 10000, 100),
        (1, "RAIL", 10000, 200),
        (2, "RAIL", 5000, 300),
        (3, "AIR", 7000, 500),
        (4, None, 1000, 0),
        (5, "AIR", 3000, 700),
        (5, "SHIP", 3000, 400),
        (6, None, 2000, 0),
        (9, None, 500, 0),
    ],
    "one_row": [(28500, 2200)],
}
AMOUNTS = {"order_total", "line_quantity"}
COLUMN = {"integer": "INTEGER", "text": "TEXT", "real": "REAL"}


def _money(hundredths: int) -> str:
    return f"{hundredths // 100}.{hundredths % 100:02}"


def _database(
    storage: str = "integer",
    rows: dict[str, list[tuple[Any, ...]]] | None = None,
    key: str = "Int",
) -> sqlite3.Connection:
    connection = sqlite3.connect(":memory:")
    for name in world.FIELDS:
        fields = world.fields(name, key)
        kinds = {"Int": "INTEGER", "Decimal": COLUMN[storage]}
        kinds |= {"UUID": "BLOB", "Bytes": "BLOB"}
        columns = ", ".join(f"{f} {kinds.get(k, 'TEXT')} NOT NULL" for f, k in fields)
        connection.execute(f"CREATE TABLE {name} ({columns}) STRICT")
        for row in (world.rows(key) if rows is None else rows).get(name, []):
            kept = [
                value
                if kind != "Decimal" or storage == "text"
                else float(value)
                if storage == "real"
                else int(value.replace(".", ""))
                for value, (_, kind) in zip(row, fields, strict=True)
            ]
            marks = ", ".join("?" * len(kept))
            connection.execute(f"INSERT INTO {name} VALUES ({marks})", kept)
    return connection


def _project(
    root: Path,
    capsys: pytest.CaptureFixture[str],
    text: str,
    storage: str = "integer",
    schema: str = world.schema("sqlite"),
    contract: Any = None,
) -> Any:
    world.write_project(root, "sqlite", {"main.pietto": schema + text})
    contract = json.dumps(contract or world.contract("sqlite"))
    contract = contract.replace("sqlite_decimal_integer", f"sqlite_decimal_{storage}")
    (root / "contract.json").write_text(contract, encoding="utf-8")
    return _emitted(root, capsys)


def _emitted(root: Path, capsys: pytest.CaptureFixture[str]) -> Any:
    main(
        ["emit-sql", "--project", str(root), "--module", "main.pietto"]
        + ["--kind", "query", "--name", "q", "--dialect", "sqlite"]
        + ["--emission-contract", "contract.json", "--format", "json"]
    )
    return json.loads(capsys.readouterr().out)


def _verified(document: Any) -> str:
    assert document["status"] == "VERIFIED", (
        document["blockers"],
        document["diagnostics"],
    )
    return str(document["sql"])


@pytest.mark.parametrize("storage", COLUMN)
@pytest.mark.parametrize("name", QUERIES)
def test_a_project_gives_each_measure_over_its_own_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str, storage: str
) -> None:
    text = world.MODELS + "query q:\n" + QUERIES[name]
    document = _project(tmp_path / "p", capsys, text, storage)
    with closing(_database(storage)) as connection:
        cursor = connection.execute(_verified(document))
        labels = [column[0] for column in cursor.description]
        rows = cursor.fetchall()
    assert rows == [
        tuple(
            _money(value) if label in AMOUNTS else value
            for label, value in zip(labels, row, strict=True)
        )
        for row in ROWS[name]
    ]


@pytest.mark.parametrize("name", QUERIES)
def test_a_file_gives_each_measure_over_its_own_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    # A single file for SQLite reads no Decimal: the amounts are Int hundredths.
    schema = world.schema("sqlite").replace("Decimal(15, 2)", "Int")
    models = world.MODELS.replace("(1 - l_discount)", "(100 - l_discount)")
    path = tmp_path / "q.pietto"
    path.write_text(schema + models + "query q:\n" + QUERIES[name], encoding="utf-8")
    main(["emit-sql", str(path), "--dialect", "sqlite", "--format", "json"])
    document = json.loads(capsys.readouterr().out)
    assert [d for d in document["diagnostics"] if d["severity"] == "error"] == []
    (sql,) = (a["sql"] for a in document["artifacts"] if a["name"] == "q")
    with closing(_database()) as connection:
        assert connection.execute(sql).fetchall() == ROWS[name]


@pytest.mark.parametrize("name", QUERIES)
def test_no_rows_give_no_group_and_one_row_without_keys(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    text = world.MODELS + "query q:\n" + QUERIES[name]
    sql = _verified(_project(tmp_path / "p", capsys, text))
    with closing(_database(rows={})) as connection:
        rows = connection.execute(sql).fetchall()
    assert rows == ([("0.00", "0.00")] if name == "one_row" else [])


def test_a_total_past_64_bits_is_exact_or_fails_by_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A total is shown as it stands. One that a group may lack is one integer again, as each total
    that `coalesce` reads."""
    most = "9" * 13 + ".99"
    orders = [(n, 1, most, "1995-01-01", "5-LOW") for n in range(10_000)]
    lines = [(0, n, most, most, "0.00", "AIR") for n in range(10_000)]
    sql = {}
    for name in ("m03", "one_row"):
        text = world.MODELS + "query q:\n" + QUERIES[name]
        sql[name] = _verified(_project(tmp_path / name, capsys, text))
    total = "99999999999999900.00"
    with closing(_database(rows={"orders": orders})) as connection:
        rows = connection.execute(sql["m03"]).fetchall()
        assert rows == [(None, 10_000, total, "0.00")]
        assert connection.execute(sql["one_row"]).fetchall() == [(total, "0.00")]
    with closing(
        _database(rows={"orders": orders[:1], "lineitem": lines})
    ) as connection:
        assert connection.execute(sql["one_row"]).fetchall() == [(most, total)]
        with pytest.raises(sqlite3.OperationalError, match="Pietto Decimal overflow"):
            connection.execute(sql["m03"]).fetchall()


def test_a_base_that_is_a_query_is_computed_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    text = """query days:
    from orders
    group by o_custkey
    select:
        day_customer = o_custkey
        day_total = sum(o_totalprice)

model days:
    customers = customer on days.day_customer == customers.c_custkey
    placed = orders on placed.o_custkey == days.day_customer
    grand = sum(day_total)

query q:
    from days
    group by customers.c_mktsegment
    select:
        customers.c_mktsegment
        grand
        placed.order_count
    order by c_mktsegment
"""
    sql = _verified(_project(tmp_path / "p", capsys, world.MODELS + text))
    assert sql.count("GROUP BY `s0`.`o_custkey`") == 1
    assert " AS MATERIALIZED (" in sql
    with closing(_database()) as connection:
        rows = connection.execute(sql).fetchall()
    assert rows == [("AUTO", "160.00", 3), ("BUILD", "120.00", 3), (None, "5.00", 1)]


@pytest.mark.parametrize("key", ["UUID", "Bytes"])
def test_a_measure_whose_rows_a_uuid_tells_apart(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], key: str
) -> None:
    """No `Bytes` is a key."""
    schema = f"""shape Par:
    pid: {key}
    amount: Int
    pk = unique(pid)

shape Kid:
    parent: {key}
    tag: Text

source par: Par = sqlite.table("par")

source kid: Kid = sqlite.table("kid")

"""
    text = """model par:
    kids = kid on kids.parent == par.pid
    whole = sum(amount)

query q:
    from par
    group by kids.tag
    select:
        kids.tag
        whole
    order by tag
"""
    contract = files.contract(
        files.source_entry("par", (("pid", key, False), ("amount", "Int", False))),
        files.source_entry("kid", (("parent", key, False), ("tag", "Text", False))),
    )
    document = _project(tmp_path / "p", capsys, text, schema=schema, contract=contract)
    if key == "Bytes":
        details = [blocker["subject"]["detail"] for blocker in document["blockers"]]
        assert details == ["group_key_not_admitted"], document
        return
    one, two = bytes(15) + b"\x01", b"\xff" * 16
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE par (pid BLOB, amount INTEGER) STRICT")
        connection.execute("CREATE TABLE kid (parent BLOB, tag TEXT) STRICT")
        connection.executemany("INSERT INTO par VALUES (?, ?)", [(one, 10), (two, 5)])
        connection.executemany(
            "INSERT INTO kid VALUES (?, ?)",
            [(one, "a"), (one, "a"), (two, "a"), (two, "b")],
        )
        rows = connection.execute(_verified(document)).fetchall()
    assert rows == [("a", 15), ("b", 5)]


@pytest.mark.parametrize("key", ("UUID", "Bytes"))
def test_a_row_is_counted_by_its_uuid_or_bytes_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], key: str
) -> None:
    world.write_keyed(tmp_path / "p", "sqlite", key, world.KEY_ALONE)
    sql = _verified(_emitted(tmp_path / "p", capsys))
    with closing(_database(key=key)) as connection:
        assert connection.execute(sql).fetchall() == world.KEY_ALONE_ROWS


# Customer 10 has the oldest order and a later one, and customer 40 an order of each priority.
_SHARED = """table oldest:
    from orders
    select day = min(o_orderdate)

model customer:
    customer_count = count()

model orders:
    customer = customer on OrderCustomer(orders, customer)
    oldest = oldest on oldest.day == orders.o_orderdate
    lines = lineitem on LineOrder(lines, orders)
    line = lineitem on LineOrder(line, orders) and line.l_orderkey == 1 and line.l_linenumber == 1
    order_count = count()
    order_share = order_count / total(order_count)

export model orders, model customer
"""
_NOT_THE_LINE = "not any(l.l_orderkey == 99 and l.l_linenumber == 1 for l in lines)"


@pytest.mark.parametrize(
    ("dimension", "more", "overlap"),
    [
        ("customer.c_mktsegment", {}, False),
        ("o_orderpriority", {}, True),
        # A path finds a row for some orders of a customer: the one row of its table, or a line that
        # its condition names.
        ("oldest.day", {}, True),
        ("line.l_shipmode", {}, True),
        # `not any(...)` keeps the orders without that line, whatever it says of the line itself.
        (
            "o_orderpriority",
            {"measures": ["order_share"], "where": [_NOT_THE_LINE]},
            True,
        ),
    ],
)
def test_the_advice_to_add_groups_holds_for_their_rows(
    tmp_path: Path, dimension: str, more: dict[str, list[str]], overlap: bool
) -> None:
    root = tmp_path / "p"
    world.write_project(
        root, "sqlite", {"main.pietto": world.schema("sqlite") + _SHARED}
    )

    def run(dimensions: list[str]) -> tuple[Any, list[tuple[Any, ...]]]:
        asked = {
            "format": "pietto.request.v1",
            "module": "main.pietto",
            "model": "orders",
            "dimensions": dimensions,
            "measures": ["customer.customer_count", *more.get("measures", [])],
            "where": more.get("where", []),
        }
        found = compile_request(
            root,
            request=json.dumps(asked).encode(),
            dialect="sqlite",
            emission_contract="contract.json",
        )
        document = json.loads(found.document)
        with closing(_database()) as connection:
            rows = connection.execute(_verified(document)).fetchall()
        return document["measures"], rows

    plan, groups = run([f"key = {dimension}"])
    _, [whole] = run([])
    keys = ["key"] if overlap else []
    first, advice = plan["outputs"][0], plan["rollups"][0]
    assert (first["overlap_keys"], first["additive"]) == (keys, not overlap)
    assert (advice["rollup"], advice["reason"]) == (
        ("recompute", "overlap") if overlap else ("sum", "disjoint")
    )
    assert advice["components"][0]["overlap_keys"] == keys
    assert whole[0] == 4
    assert (sum(row[1] for row in groups) == whole[0]) is not overlap


# Twelve lines of one order: an average of 1/12, of which 0.06 is half a cent.
_TWELFTH = {
    "orders": [(1, 10, "0.06", "1995-01-05", "5-LOW")],
    "lineitem": [
        (1, line, "1.00" if line == 1 else "0.00", "12.00", "0.06", "AIR")
        for line in range(1, 13)
    ],
}
_ROUNDED = """TAX: Decimal(3, 2) = 0.06

model orders:
    lines = lineitem on LineOrder(lines, orders)
    order_count = count()
    price = sum(o_totalprice)
    by_price = round(lines.mean * price, 2)

model lineitem:
    mean = avg(l_quantity)
    rate = max(l_discount)
    exact = round(mean * TAX, 2)

"""


@pytest.mark.parametrize(
    ("value", "expected"),
    [
        ("lines.exact", "0.01"),
        ("round(lines.mean * 0.06, 2)", "0.01"),
        ("round(-(lines.mean * lines.rate), 2)", "-0.01"),
        ('round(lines.mean * 0.18, 2, "half_even")', "0.02"),
        ("round(lines.mean * coalesce(lines.rate, 1), 2)", "0.01"),
        # Beside a key, which every relation of the plan has, and a value of another relation.
        ("round(lines.mean * o_totalprice, 2)", "0.01"),
        ("round(lines.mean * price, 2)", "0.01"),
        ("by_price", "0.01"),
        ("round(lines.mean * price * count() window(), 2)", "0.01"),
    ],
)
def test_another_measure_leaves_a_rounded_average_as_it_is(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str, expected: str
) -> None:
    """The exact average is rounded once, whichever queries compute it and what stands beside it."""

    found = []
    for name, more in (("alone", ""), ("beside", "        order_count\n")):
        text = _ROUNDED + (
            "query q:\n    from orders\n    group by o_orderkey, o_totalprice\n"
            f"    select:\n        r = {value}\n{more}"
        )
        document = _project(tmp_path / name, capsys, text)
        with closing(_database(rows=_TWELFTH)) as connection:
            [row] = connection.execute(_verified(document)).fetchall()
        codes = [item["code"] for item in document["diagnostics"]]
        found.append((row[0], document["columns"][0]["logical_type"], codes))
    assert found[0][0] == expected
    assert found[1] == found[0]


@pytest.mark.parametrize(
    ("item", "having", "expected", "warned"),
    [
        # A window orders by the value that `select` would show: 0.01 before 0.00.
        (
            "rank() window(order by round(lines.mean * 0.06, 2) desc)",
            "",
            [(1, 1), (2, 2)],
            [],
        ),
        # `having` reads an output by its name, and rounds the average first in a value of its own.
        ("round(lines.mean * 0.06, 2)", "r > 0", [(1, "0.01")], []),
        ("count()", "round(lines.mean * 0.06, 2) > 0", [], ["PIE-S2115"]),
    ],
)
def test_another_measure_leaves_what_reads_a_rounded_average(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    item: str,
    having: str,
    expected: list[tuple[Any, ...]],
    warned: list[str],
) -> None:
    rows = {name: [*kept] for name, kept in _TWELFTH.items()}
    rows["orders"].append((2, 10, "0.06", "1995-01-05", "5-LOW"))
    rows["lineitem"] += [
        (2, line, "1.00" if line == 1 else "0.00", "12.00", "0.06", "AIR")
        for line in range(1, 14)
    ]
    for name, more in (("alone", ""), ("beside", "        order_count\n")):
        text = _ROUNDED + (
            "query q:\n    from orders\n    group by o_orderkey\n    select:\n"
            f"        o_orderkey\n        r = {item}\n{more}"
            + (f"    having {having}\n" if having else "")
            + "    order by o_orderkey\n"
        )
        document = _project(tmp_path / name, capsys, text)
        assert [item["code"] for item in document["diagnostics"]] == warned, name
        with closing(_database(rows=rows)) as connection:
            found = connection.execute(_verified(document)).fetchall()
        assert [row[:2] for row in found] == expected, name
