"""`union`, `intersect` and `except` in SQLite project SQL (docs/spec/sqlite-project-v1.md)."""

from __future__ import annotations

import json
import sqlite3
from collections import Counter
from collections.abc import Sequence
from contextlib import closing
from decimal import Decimal
from itertools import count
from pathlib import Path
from typing import Any

import pytest

import _pietto_sql_sqlite as sqlite
from pietto.compiler import compile_sql

# id, amount, note, ok, price
ROWS = (
    (1, 5, "a", 1, 0.0),
    (2, 5, "a", 1, -0.0),
    (3, 5, "A", 0, 1.5),
    (4, 7, None, 0, 1.5),
    (5, 7, None, 0, 1.5),
    (6, 8, "a ", 1, 2.5),
)


def _emit(
    tmp_path: Path,
    body: str,
    document: dict[str, Any] | None = None,
    header: str = sqlite.HEADER,
) -> tuple[str, dict[str, Any]]:
    root = sqlite.write(tmp_path / "project", body, document or _contract(), header)
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="result",
        dialect="sqlite",
        emission_contract="contract.json",
    )
    return emission.status, json.loads(emission.document)


def _contract() -> dict[str, Any]:
    return sqlite.contract()


def _sql(tmp_path: Path, body: str) -> str:
    status, document = _emit(tmp_path, body)
    assert status == "VERIFIED", document["blockers"]
    return document["sql"]


def _run(sql: str, rows: Sequence[tuple[object, ...]] = ROWS) -> list[Any]:
    with sqlite3.connect(":memory:") as database:
        # The operations compare text by its bytes, whatever the column says.
        database.execute(
            "CREATE TABLE orders(id INTEGER, amount INTEGER, note TEXT COLLATE NOCASE,"
            " ok INTEGER, price REAL)"
        )
        database.executemany("INSERT INTO orders VALUES (?, ?, ?, ?, ?)", rows)
        return database.execute(sql).fetchall()


_SIDES = """\
query a:
    from orders
    where id != 6
    select note, amount

query b:
    from orders
    where id in (1, 4, 6)
    select text = note, n = amount

"""


def test_the_operands_stand_under_each_other_in_the_input_of_one_select(
    tmp_path: Path,
) -> None:
    sql = _sql(tmp_path, _SIDES + "query result:\n    union all a, b\n")
    assert sql.split(") SELECT ", 1)[1] == (
        "`s0`.`c0` AS `note`, `s0`.`c1` AS `amount` FROM ("
        "SELECT `s1`.`c0` AS `c0`, `s1`.`c1` AS `c1` FROM `q0` AS `s1` UNION ALL "
        "SELECT `s2`.`c0` AS `c0`, `s2`.`c1` AS `c1` FROM `q1` AS `s2`) AS `s0`"
    )


@pytest.mark.parametrize(
    ("quantifier", "tail"),
    (
        ("distinct", ""),
        (
            "all",
            ", ROW_NUMBER() OVER (PARTITION BY `s1`.`note` COLLATE BINARY) AS `copy`",
        ),
    ),
)
def test_a_set_that_compares_rows_compares_text_by_its_bytes(
    tmp_path: Path, quantifier: str, tail: str
) -> None:
    body = (
        "query notes:\n    from orders\n    select note\n\n"
        f"query result:\n    intersect {quantifier} notes, notes\n"
    )
    sql = _sql(tmp_path, body)
    assert "`c0` COLLATE BINARY AS `c0`" in sql
    assert "INTERSECT SELECT" in sql and sql.count("ROW_NUMBER") == 2 * bool(tail)


@pytest.mark.parametrize("quantifier", ("all", "distinct"))
@pytest.mark.parametrize("kind", ("union", "intersect", "except"))
@pytest.mark.parametrize("operands", ("a, b", "b, a", "a, b, a", "a, b, b"))
def test_each_row_comes_as_often_as_the_law_says(
    tmp_path: Path, kind: str, quantifier: str, operands: str
) -> None:
    sides = {
        "a": Counter((r[2], r[1]) for r in ROWS if r[0] != 6),
        "b": Counter((r[2], r[1]) for r in ROWS if r[0] in (1, 4, 6)),
    }
    first, *others = (sides[name] for name in operands.split(", "))
    want = first.copy()
    for side in others:
        if kind == "union":
            want += side
        elif kind == "intersect":
            want &= side
        elif quantifier == "all":
            want -= side
        else:
            want = Counter({row: 1 for row in want if row not in side})
    if quantifier == "distinct":
        want = Counter(dict.fromkeys(want, 1))
    sql = _sql(tmp_path, f"{_SIDES}query result:\n    {kind} {quantifier} {operands}\n")
    assert Counter(_run(sql)) == want


@pytest.mark.parametrize("kind", ("union", "intersect", "except"))
def test_a_Float_set_holds_one_zero(tmp_path: Path, kind: str) -> None:
    body = (
        "query a:\n    from orders\n    where id == 2\n    select price\n\n"
        "query b:\n    from orders\n    where id == {}\n    select price\n\n"
        f"query result:\n    {kind} distinct a, b\n"
    ).format(3 if kind == "except" else 1)
    assert [str(value) for (value,) in _run(_sql(tmp_path, body))][0] == "0.0"


def test_tables_values_and_sets_are_operands_and_a_set_is_read_as_any_relation(
    tmp_path: Path,
) -> None:
    body = (
        "table extra:\n    values(id: Int, note: Text | None):\n"
        '        1, "a"\n        9, None\n\n'
        "table notes:\n    from orders\n    select id, note\n\n"
        "table both:\n    union all notes, extra\n\n"
        "table more:\n    except all both, extra\n\n"
        "query result:\n    from more\n    inner join both on more.id == both.id\n"
        "    where any(o.id == more.id for o in orders)\n"
        "    group by more.id\n    select id = more.id, n = count()\n    order by id\n"
    )
    assert _run(_sql(tmp_path, body)) == [
        (1, 2),
        (2, 1),
        (3, 1),
        (4, 1),
        (5, 1),
        (6, 1),
    ]
    whole = "query result:\n    union all orders, orders\n"
    assert Counter(_run(_sql(tmp_path / "whole", whole))) == Counter((*ROWS, *ROWS))


def test_a_reader_that_counts_reads_no_column(tmp_path: Path) -> None:
    body = _SIDES + (
        "table t:\n    union all a, b\n\n"
        "query result:\n    from t\n    select n = count()\n"
    )
    sql = _sql(tmp_path, body)
    assert "note" not in sql.split("WHERE", 1)[0]
    assert _run(sql) == [(8,)]


def test_a_test_of_the_reader_runs_on_no_row_that_the_set_leaves_out(
    tmp_path: Path,
) -> None:
    """SQLite can copy a WHERE into the operands, where 2**62 * 2 would end the statement."""
    body = (
        f"table large:\n    values(amount: Int):\n        {2**62}\n\n"
        "query all_of_them:\n    from orders\n    select amount\n\n"
        "table t:\n    except distinct all_of_them, large\n\n"
        "query result:\n    from t\n    where amount * 2 > 10\n    select amount\n"
    )
    sql = _sql(tmp_path, body)
    assert sql.count("AS MATERIALIZED") >= 1
    rows = ((1, 2**62, None, 1, 0.0), (2, 7, None, 1, 0.0))
    assert _run(sql, rows) == [(7,)]


@pytest.mark.parametrize("storage", ("integer", "text"))
def test_Decimals_meet_as_exact_values(tmp_path: Path, storage: str) -> None:
    """A sum stands as two parts in one text beside a field's one integer."""
    body = (
        "query one:\n    from orders\n    select price\n\n"
        "query total:\n    from orders\n    select price = sum(price)\n\n"
        "query result:\n    union distinct one, total\n"
    )
    document = sqlite.money_contract(storage)
    status, emitted = _emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "VERIFIED", emitted["blockers"]
    prices = [Decimal("1.50"), Decimal("1.50"), Decimal("-3.00"), Decimal("0.00")]
    kept = [str(p) if storage == "text" else int(p * 100) for p in prices]
    with sqlite3.connect(":memory:") as database:
        declared = sqlite.MONEY_DECLARED[storage]
        database.execute(f"CREATE TABLE orders(id, price {declared}, rate, qty)")
        database.executemany(
            "INSERT INTO orders VALUES (?, ?, NULL, 0)", list(enumerate(kept))
        )
        rows = database.execute(emitted["sql"]).fetchall()
    assert sorted(rows) == [("-3.00",), ("0.00",), ("1.50",)]
    assert emitted["columns"][0]["correspondence"].keys() >= {"set_column", "export"}


@pytest.mark.parametrize("kind", ("union", "intersect", "except"))
def test_UUIDs_and_times_compare_as_they_are_stored(tmp_path: Path, kind: str) -> None:
    """The 16 bytes of a UUID are its value."""
    fields = (("u", "UUID", True), ("d", "Date", True), ("t", "Timestamp", True))
    entry = sqlite.contract(sqlite.source_entry(fields=(("id", "Int", False), *fields)))
    header = (
        "shape Entry:\n    id: Int\n    u: UUID | None\n    d: Date | None\n"
        "    t: Timestamp | None\n\n"
        'source orders: Entry = sqlite.table("orders")\n'
    )
    sides = "".join(
        f"query {name}:\n    from orders\n    where id in {ids}\n    select u, d, t\n\n"
        for name, ids in (("a", (1, 2, 3)), ("b", (3, 4)))
    )
    one, two = bytes(range(16)), bytes(range(1, 17))
    day, time = "2026-12-24", "2026-12-24 18:00:00.000000"
    rows = [(1, one, day, time), (2, two, day, None), (3, None, None, None)]
    rows.append((4, one, day, time))
    want = {
        "union": Counter(row[1:] for row in rows[:3]),
        "intersect": Counter(row[1:] for row in (rows[0], rows[2])),
        "except": Counter([rows[1][1:]]),
    }
    body = f"{sides}query result:\n    {kind} distinct a, b\n"
    status, document = _emit(tmp_path, body, entry, header)
    assert status == "VERIFIED", document["blockers"]
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE orders(id, u BLOB, d TEXT, t TEXT)")
        database.executemany("INSERT INTO orders VALUES (?, ?, ?, ?)", rows)
        assert Counter(database.execute(document["sql"]).fetchall()) == want[kind]


def test_a_type_that_SQLite_does_not_read_is_refused_at_its_field(
    tmp_path: Path,
) -> None:
    header = sqlite.HEADER.replace("price: Float", "price: Json")
    assert header != sqlite.HEADER
    body = "query result:\n    union all orders, orders\n"
    status, document = _emit(tmp_path, body, None, header)
    details = [b["subject"]["detail"] for b in document["blockers"]]
    assert status == "BLOCKED" and "field_type_not_admitted" in details


@pytest.mark.parametrize("storage", ("integer", "text"))
def test_Decimals_of_other_places_Ints_and_None_share_a_column(
    tmp_path: Path, storage: str
) -> None:
    body = (
        "query a:\n    from orders\n    select v = price, w = rate\n\n"
        "query b:\n    from orders\n    select v = rate, w = None\n\n"
        "query c:\n    from orders\n    select v = id, w = qty\n\n"
        "query result:\n    union distinct a, b, c\n"
    )
    document = sqlite.money_contract(storage)
    status, emitted = _emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "VERIFIED", emitted["blockers"]
    kept = [
        [str(price), str(rate), "3"]
        if storage == "text"
        else [int(price * 100), int(rate * 10000), 3]
        for price, rate in (
            (Decimal("1.50"), Decimal("1.5000")),
            (Decimal("-0.05"), Decimal("0.0001")),
        )
    ]
    with sqlite3.connect(":memory:") as database:
        declared = sqlite.MONEY_DECLARED[storage]
        columns = ", ".join(f"{name} {declared}" for name in ("price", "rate", "qty"))
        database.execute(f"CREATE TABLE orders(id INTEGER, {columns})")
        database.executemany(
            "INSERT INTO orders VALUES (?, ?, ?, ?)",
            [(at, *row) for at, row in enumerate(kept, 1)],
        )
        rows = Counter(database.execute(emitted["sql"]).fetchall())
    assert rows == Counter(
        [
            ("1.5000", "1.5000"),
            ("-0.0500", "0.0001"),
            ("1.5000", None),
            ("0.0001", None),
            ("1.0000", "3.0000"),
            ("2.0000", "3.0000"),
        ]
    )


def test_a_reader_knows_the_bounds_of_operands_with_other_places(
    tmp_path: Path,
) -> None:
    body = (
        "query result:\n    from t\n    select twice = v * 2\n\n"
        "table t:\n    union all a, b\n\n"
        "query a:\n    from orders\n    select v = price\n\n"
        "query b:\n    from orders\n    select v = rate\n"
    )
    document = sqlite.money_contract("integer")
    status, emitted = _emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "VERIFIED", emitted["blockers"]
    assert "overflow" not in emitted["sql"]


def test_an_Int_past_the_digits_of_the_column_fails_beside_a_Decimal(
    tmp_path: Path,
) -> None:
    body = (
        "query a:\n    from orders\n    select v = price\n\n"
        "query b:\n    from orders\n    select v = id\n\n"
        "query result:\n    union all a, b\n"
    )
    document = sqlite.money_contract("integer")
    status, emitted = _emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "VERIFIED", emitted["blockers"]
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE orders(id, price, rate, qty)")
        database.execute(f"INSERT INTO orders VALUES ({10**18}, 5, NULL, 0)")
        rows = database.execute(emitted["sql"]).fetchall()
        assert sorted(rows) == [("0.05",), (f"{10**18}.00",)]
        database.execute("UPDATE orders SET id = 9223372036854775807")
        with pytest.raises(sqlite3.Error, match="Pietto Decimal overflow"):
            database.execute(emitted["sql"]).fetchall()


def test_Durations_stand_in_a_set_as_their_microseconds(tmp_path: Path) -> None:
    body = (
        "query a:\n    from orders\n    select d = minutes(amount)\n\n"
        "query b:\n    from orders\n    where id == 6\n    select d = minutes(id - 1)\n\n"
        "query result:\n    except distinct a, b\n"
    )
    assert Counter(_run(_sql(tmp_path, body))) == Counter(
        [(420_000_000,), (480_000_000,)]
    )


@pytest.mark.parametrize(("operands", "status"), ((500, "VERIFIED"), (501, "BLOCKED")))
def test_a_compound_has_at_most_500_operands(
    tmp_path: Path, operands: int, status: str
) -> None:
    listed = ", ".join(["orders"] * operands)
    found, document = _emit(tmp_path, f"query result:\n    union all {listed}\n")
    assert found == status
    if status == "BLOCKED":
        assert [b["subject"]["detail"] for b in document["blockers"]] == [
            "generated_structure_limit_exceeded"
        ]
    else:
        assert len(_run(document["sql"])) == operands * len(ROWS)


def test_a_recursive_let_walks_a_table(tmp_path: Path) -> None:
    """Its layers meet in a `union all`, so it needs no rule of its own."""
    body = (
        "query result:\n    let walk:\n        recursive union all limit 2:\n"
        "            anchor orders.id\n            step orders.id, orders.amount\n"
        "    from walk\n    select vertex, depth\n"
    )
    layer = Counter(row[0] for row in ROWS)
    want = Counter((vertex, 0) for vertex in layer.elements())
    for depth in (1, 2):
        layer = Counter(r[1] for v in layer.elements() for r in ROWS if r[0] == v)
        want.update((vertex, depth) for vertex in layer.elements())
    assert Counter(_run(_sql(tmp_path, body))) == want


@pytest.mark.parametrize(
    ("limit", "column"),
    (
        ("0", "depth"),
        ("1", "vertex_1"),
        ("1 as paths", "path_0_1"),
        ("8 as distances", "distance"),
    ),
)
def test_a_step_requires_each_destination_column_even_in_a_partial_read(
    tmp_path: Path, limit: str, column: str
) -> None:
    contract = sqlite.contract(
        sqlite.wanted_source("orders"), sqlite.wanted_source("stock")
    )
    body = (
        f"query result:\n    let walk:\n        recursive union all limit {limit}:\n"
        "            anchor (orders.id, orders.amount)\n"
        "            step (stock.id, stock.amount), (stock.shop, stock.wanted)\n"
        f"    from walk\n    select {column}\n"
    )
    status, document = _emit(tmp_path, body, contract, sqlite.WANTED_HEADER)
    assert status == "VERIFIED", document["blockers"]
    with closing(sqlite3.connect(":memory:")) as database:
        for table in ("orders", "stock"):
            database.execute(f"CREATE TABLE {table}(id, amount, wanted, shop)")
        for denied in ("shop", "wanted"):
            database.set_authorizer(
                lambda action, table, field, *_, denied=denied: (
                    sqlite3.SQLITE_DENY
                    if action == sqlite3.SQLITE_READ
                    and table == "stock"
                    and field == denied
                    else sqlite3.SQLITE_OK
                )
            )
            with pytest.raises(sqlite3.DatabaseError, match="prohibited"):
                database.execute(document["sql"])


def test_an_outer_JOIN_finds_the_rows_of_a_set_by_an_index(tmp_path: Path) -> None:
    """The operands carry the CAST: SQLite builds no index of a value above the compound."""
    body = _SIDES + (
        "table t:\n    union all a, b\n\n"
        "query result:\n    from orders\n    left join t on t.amount == orders.id\n"
        "    select id = orders.id\n"
    )
    sql = _sql(tmp_path, body)
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE orders(id, amount, note, ok, price)")
        plan = database.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    assert any("USING AUTOMATIC" in row[3] for row in plan), plan


def test_a_reader_with_many_outputs_reads_a_wide_union_all_computed_once(
    tmp_path: Path,
) -> None:
    """SQLite writes a reader into every operand of a `union all`, times its outputs."""
    outputs = "".join(
        f"        v{n} = id * {n} + amount * {n + 1}\n" for n in range(40)
    )
    reader = "query result:\n    from t\n    where amount > 5\n    select:\n" + outputs
    for operands, stored in ((400, True), (4, False)):
        listed = ", ".join(["orders"] * operands)
        body = f"table t:\n    union all {listed}\n\n{reader}"
        sql = _sql(tmp_path / str(operands), body)
        assert ("AS MATERIALIZED" in sql) == stored
        assert len(_run(sql)) == 3 * operands


@pytest.mark.parametrize("computed", (True, False))
def test_a_time_call_reads_once_what_an_operand_computes(
    tmp_path: Path, computed: bool
) -> None:
    """SQLite writes the operand's value at each place where the call reads it."""
    entry = sqlite.contract(
        sqlite.source_entry(fields=(("id", "Int", False), ("at", "Timestamp", False)))
    )
    header = (
        "shape Entry:\n    id: Int\n    at: Timestamp\n\n"
        'source orders: Entry = sqlite.table("orders")\n'
    )
    moved = "at + minutes(id)" if computed else "at"
    body = (
        "query result:\n    from t\n    select later = at + hours(id)\n\n"
        "table t:\n    union all orders, moved\n\n"
        f"query moved:\n    from orders\n    select id, at = {moved}\n"
    )
    status, document = _emit(tmp_path, body, entry, header)
    assert status == "VERIFIED", document["blockers"]
    assert (" AS o0" in document["sql"]) == computed
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE orders(id INTEGER, at TEXT)")
        time = "2026-12-24 18:00:00.000000"
        database.execute("INSERT INTO orders VALUES (1, ?)", (time,))
        rows = [row[0][11:16] for row in database.execute(document["sql"])]
    assert sorted(rows) == ["19:00", "19:01" if computed else "19:00"]


@pytest.mark.parametrize("operation", ("union all", "union distinct"))
def test_the_tests_of_a_reader_keep_their_order(tmp_path: Path, operation: str) -> None:
    """SQLite copies them into each operand, the last one first, where 2**62 * 2 fails."""
    body = (
        "query result:\n    from t\n    where amount != 5 and id * 2 > 10\n"
        "    select n = count()\n\n"
        f"table t:\n    {operation} orders, orders\n"
    )
    rows = ((2**62, 5, None, 1, 0.0), (7, 7, None, 1, 0.0))
    assert _run(_sql(tmp_path, body), rows) == [(1 if "distinct" in operation else 2,)]


def test_a_check_of_the_reader_stands_behind_a_quotient_of_an_operand(
    tmp_path: Path,
) -> None:
    """SQLite tests a value with a subquery last, and 2**62 * 2 fails."""
    body = (
        "query result:\n    from t\n    where v != 0 and id * 2 > 10\n    select id\n\n"
        "table t:\n    union all a, b\n\n"
        "query a:\n    from orders\n    select id, v = round(price / 3, 2)\n\n"
        "query b:\n    from orders\n    select id, v = price\n"
    )
    document = sqlite.money_contract("integer")
    status, emitted = _emit(tmp_path, body, document, sqlite.MONEY_HEADER)
    assert status == "VERIFIED", emitted["blockers"]
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE orders(id INTEGER, price, rate, qty)")
        rows = ((2**62, 0, None, 0), (7, 300, None, 0))
        database.executemany("INSERT INTO orders VALUES (?, ?, ?, ?)", rows)
        assert database.execute(emitted["sql"]).fetchall() == [(7,), (7,)]


def test_a_guard_of_the_reader_holds_beside_few_rows(tmp_path: Path) -> None:
    """A `union all` computed once would divide by zero for the row that the guard leaves out."""
    body = (
        "query result:\n    from few\n    inner join t on t.id == few.id\n"
        "    where t.amount != 5\n    select t.id, t.share\n\n"
        "query few:\n    from orders\n    group by id\n    select id, n = count()\n\n"
        "table t:\n    union all a, a_too\n\n"
    ) + "".join(
        f"query {name}:\n    from orders\n    inner join customers on customers.id == orders.id\n"
        "    select orders.id, orders.amount, share = 100 % (orders.amount - 5)\n\n"
        for name in ("a", "a_too")
    )
    header = sqlite.HEADER + sqlite.HEADER.replace("Order", "Customer").replace(
        "orders", "customers"
    )
    document = sqlite.contract(sqlite.source_entry(), sqlite.source_entry("customers"))
    status, emitted = _emit(tmp_path, body, document, header)
    assert status == "VERIFIED", emitted["blockers"]
    with sqlite3.connect(":memory:") as database:
        for table in ("orders", "customers"):
            database.execute(f"CREATE TABLE {table}(id, amount, note, ok, price)")
            rows = [(1, 5, None, 1, 0.0), (2, 8, None, 1, 0.0)]
            database.executemany(f"INSERT INTO {table} VALUES (?, ?, ?, ?, ?)", rows)
        assert database.execute(emitted["sql"]).fetchall() == [(2, 1), (2, 1)]


@pytest.mark.parametrize("operation", ("intersect all", "except distinct"))
def test_a_guard_holds_over_a_set_that_SQLite_stores(
    tmp_path: Path, operation: str
) -> None:
    """SQLite writes the 5 into the guard, which then leaves out no row, and 2**62 * 2 fails."""
    second = "id != 9" if operation == "intersect all" else "id == 9"
    body = (
        "query result:\n    from t\n"
        "    where top < 100 and top * 2 > 1 and top == 5\n    select amount, top\n\n"
        f"table t:\n    {operation} a, b\n\n"
        "query a:\n    from orders\n    group by amount\n    select amount, top = max(id)\n\n"
        f"query b:\n    from orders\n    where {second}\n    select amount, top = id\n"
    )
    rows = ((2**62, 1, None, 1, 0.0), (5, 2, None, 1, 0.0), (4, 2, None, 1, 0.0))
    sql = _sql(tmp_path, body)
    assert "AS MATERIALIZED" in sql
    assert _run(sql, rows) == [(2, 5)]


def test_an_except_that_a_JOIN_reads_ends_in_a_select_without_rows(
    tmp_path: Path,
) -> None:
    """SQLite takes 500 SELECTs in a compound, so one of 500 operands stays as it is."""
    end = " EXCEPT SELECT NULL FROM `main`.`orders` WHERE 0)"
    ids = "query ids:\n    from orders\n    select id\n\n"
    none = "query none:\n    from orders\n    where id > 5\n    select id\n\n"
    joined = "from t\n    inner join orders on orders.id == t.id\n    select t.id"
    for operands, reader, written in (
        (2, joined, True),
        (2, "from t\n    select id", False),
        (499, joined, True),
        (500, joined, False),
    ):
        body = f"query result:\n    {reader}\n\n{ids}{none}"
        body += f"table t:\n    except distinct ids{', none' * (operands - 1)}\n"
        sql = _sql(tmp_path / f"{operands}{written}", body)
        assert (end in sql) == written, sql
        assert sorted(_run(sql)) == [(1,), (2,), (3,), (4,), (5,)]


def _many_sources(tmp_path: Path, number: int, *, queries: bool) -> str:
    """A JOIN of the last source with an EXCEPT, whose first operand unites all of them."""
    names = [f"t{n}" for n in range(number)]
    header = "".join(
        sqlite.HEADER.replace("Order", f"Of_{name}").replace("orders", name)
        for name in names
    )
    body = f"query result:\n    let own = {names[-1]}\n    from rest\n"
    body += "    inner join own on own.id == rest.id\n    select rest.id\n\n"
    body += (
        "table rest:\n    except distinct every, few\n\ntable every:\n    union all "
    )
    if queries:
        body += f"{', '.join(f'q{name}' for name in names)}\n\n"
        body += "table few:\n    values(id: Int):\n        2\n\n"
        body += "".join(
            f"query q{name}:\n    from {name}\n    select id\n\n" for name in names
        )
    else:
        body += f"{', '.join(names)}\n\nquery few:\n    from t0\n    where id == 2\n"
        body += "    select id, amount, note, ok, price\n"
    document = sqlite.contract(*(sqlite.source_entry(name) for name in names))
    status, emitted = _emit(tmp_path, body, document, header)
    assert status == "VERIFIED", emitted["blockers"]
    return emitted["sql"]


@pytest.mark.parametrize(("number", "queries"), ((65, True), (8, True), (8, False)))
def test_an_except_reads_the_tables_of_its_first_operand_one_by_one(
    tmp_path: Path, number: int, queries: bool
) -> None:
    """SQLite joins at most 64 tables, and each source here is a view of a JOIN of nine."""
    sql = _many_sources(tmp_path, number, queries=queries)
    with sqlite3.connect(":memory:") as database:
        database.execute("CREATE TABLE base(id, amount, note, ok, price)")
        database.executemany(
            "INSERT INTO base VALUES (?, 5, 'a', 1, 0.0)", [(1,), (2,)]
        )
        joined = " ".join(f"JOIN base b{n} ON b{n}.id = b0.id" for n in range(1, 9))
        for n in range(number):
            database.execute(f"CREATE VIEW t{n} AS SELECT b0.* FROM base b0 {joined}")
        assert database.execute(sql).fetchall() == [(1,)]


def test_an_except_with_many_tables_of_one_row_leaves_a_JOIN_its_index(
    tmp_path: Path,
) -> None:
    """After ANALYZE SQLite knows how small they are, and one table of many rows is enough."""
    sql = _many_sources(tmp_path, 10, queries=True)
    steps = []
    for size in (1000, 4000):
        with sqlite3.connect(":memory:") as database:
            for n in range(10):
                database.execute(
                    f"CREATE TABLE t{n}(id INTEGER, amount, note, ok, price)"
                )
                database.executemany(
                    f"INSERT INTO t{n}(id) VALUES (?)",
                    [(row,) for row in range(size if n > 7 else 1)],
                )
            database.execute("ANALYZE")
            ticks = count()
            database.set_progress_handler(lambda: next(ticks) < 0, 100)
            assert len(database.execute(sql).fetchall()) == size - 1
            steps.append(next(ticks))
    assert steps[1] < 7 * steps[0], (steps, sql)


@pytest.mark.parametrize(
    "reader",
    (
        # SQLite would compute 2 * 2**62 for the row that the guard leaves out.
        "from t\n    inner join other on t.id < 100 and t.v == other.amount * 2\n"
        "    select t.id, other.amount\n",
        "from t\n    inner join other on t.v == other.amount * 2 and t.id < 100\n"
        "    select t.id, other.amount\n",
        "from pairs\n    where id < 100\n    select id, amount\n\n"
        "query pairs:\n    let other = orders\n    from t\n"
        "    inner join other on t.v == other.amount * 2\n"
        "    select distinct t.id, other.amount\n",
    ),
)
def test_a_guard_beside_or_behind_a_test_of_two_calculations_holds(
    tmp_path: Path, reader: str
) -> None:
    body = (
        f"query result:\n    {'let other = orders' if 'pairs' not in reader else ''}\n    {reader}\n"
        "table t:\n    union all a, b\n\n"
        "query a:\n    from orders\n    select id, v = id * 2\n\n"
        "query b:\n    from orders\n    select id, v = amount\n"
    )
    rows = ((2**62, 1, None, 1, 0.0), (1, 1, None, 1, 0.0), (3, 2, None, 1, 0.0))
    found = _run(_sql(tmp_path, body), rows)
    assert sorted(set(found)) == [(1, 1), (3, 1)]


@pytest.mark.parametrize(
    "facts",
    (
        "table facts:\n    union all a, b\n",
        "table facts:\n    union distinct a, b\n",
        "query facts:\n    from every\n    select k, v\n\ntable every:\n    union distinct a, b\n",
    ),
)
@pytest.mark.parametrize(
    ("value", "found"),
    (
        ("id + 1", "facts.v == t.id * 2 - 1"),
        ("id + 1", "same_value(t.id * 2 - 1, facts.v)"),
        ("id", "same_value(facts.v, t.id * 2 - 1)"),
    ),
)
@pytest.mark.parametrize("guard", ("facts.k == t.amount", "facts.k <= t.amount"))
@pytest.mark.parametrize("where", (False, True))
def test_a_check_waits_for_a_guard_that_reads_a_set(
    tmp_path: Path, facts: str, value: str, found: str, guard: str, where: bool
) -> None:
    """The guard leaves out the row of t with 2**62, which SQLite would look up in the set."""
    test = f"{found}\n    where {guard}" if where else f"{guard} and {found}"
    left = "left join z on z.id == facts.k" if where else ""
    body = (
        f"query result:\n    let t = orders\n    let z = orders\n    from facts\n    {left}\n"
        f"    inner join t on {test}\n"
        f"    select facts.k, t.id\n\n{facts}\n"
        f"query a:\n    from orders\n    select k = id, v = {value}\n\n"
        "query b:\n    from orders\n    select k = id, v = id\n"
    )
    rows = ((2**62, -1, None, 1, 0.0), (1, 1, None, 1, 0.0), (4, 4, None, 1, 0.0))
    assert set(_run(_sql(tmp_path, body), rows)) == {(1, 1)}


@pytest.mark.parametrize(
    "operation", ("union all", "union distinct", "except distinct")
)
@pytest.mark.parametrize("guard", ("q.id < 100", "q.amount == z.amount"))
def test_a_check_in_a_same_value_waits_for_a_guard_of_a_left_join(
    tmp_path: Path, operation: str, guard: str
) -> None:
    """SQLite finds the rows of z first, and tests the guard for each of them."""
    body = (
        "query result:\n    let z = few\n    from q\n"
        f"    left join z on {guard} and same_value(q.id * 2, z.id)\n    select q.id, own = z.id\n\n"
        f"table q:\n    {operation} a, b\n\n"
        "query a:\n    from orders\n    select id, amount\n\n"
        "query b:\n    from orders\n    where id == 3\n    select id, amount\n\n"
        "query few:\n    from orders\n    where id < 100\n    select id, amount\n"
    )
    rows = ((2**62, 1, None, 1, 0.0), (1, 7, None, 1, 0.0), (2, 7, None, 1, 0.0))
    found = _run(_sql(tmp_path, body), rows)
    assert sorted(found) == [(1, 2), (2, None), (2**62, None)]


@pytest.mark.parametrize(
    "reader",
    (
        "from orders\n    inner join d40 on d40.id == orders.id\n"
        "    select orders.id, d40.amount\n    order by orders.id, d40.amount\n",
        "from d40\n    select distinct id, amount\n",
    ),
)
@pytest.mark.parametrize(
    "level",
    (
        "table d{n}:\n    union distinct d{a}, d{a}\n",
        "table d{n}:\n    intersect all d{a}, d{a}\n",
        "table d{n}:\n    except all d{a}, d{b}\n",
        "table d{n}:\n    union all e{n}, f{n}\n\n"
        "query e{n}:\n    from d{a}\n    where id > {n}\n    select id, amount\n\n"
        "query f{n}:\n    from d{a}\n    select id, amount = amount + 1\n",
        "table d{n}:\n    union all e{n}, d{b}\n\n"
        "query e{n}:\n    from d{a}\n    select distinct id, amount\n",
    ),
)
def test_each_column_of_a_chain_of_sets_is_looked_at_once(
    tmp_path: Path, level: str, reader: str
) -> None:
    """Each set reads two before it, so looking again would double the work 40 times."""
    body = f"query result:\n    {reader}\n"
    for n in (0, 1):
        body += f"query d{n}:\n    from orders\n    select id, amount\n\n"
    for n in range(2, 41):
        body += level.format(n=n, a=n - 1, b=n - 2) + "\n"
    status, _ = _emit(tmp_path, body)
    assert status in ("VERIFIED", "BLOCKED")


@pytest.mark.parametrize("operation", ("union all", "union distinct"))
@pytest.mark.parametrize(
    "test", ("same_value(facts.v * 2, x.id)", "x.id == facts.v * 2")
)
@pytest.mark.parametrize("negated", (False, True))
def test_a_lookup_in_any_waits_for_a_checked_column_of_a_set(
    tmp_path: Path, operation: str, test: str, negated: bool
) -> None:
    predicate = f"any(facts.k > 0 and facts.v < 100 and {test} for x in few)"
    body = (
        f"query result:\n    from facts\n    where {'not ' if negated else ''}{predicate}\n"
        f"    select k, v\n\ntable facts:\n    {operation} a, b\n\n"
        "query a:\n    from orders\n    select k = amount, v = id + 1\n\n"
        "query b:\n    from orders\n    group by amount\n    select k = amount, v = max(id)\n\n"
        "query few:\n    from orders\n    select k = amount, id\n"
    )
    rows = ((2**62, 1, None, 1, 0.0), (1, 2, None, 1, 0.0), (4, 3, None, 1, 0.0))
    found = sorted(_run(_sql(tmp_path, body), rows))
    if negated:
        assert found == [(1, 2**62), (1, 2**62 + 1), (2, 1), (3, 4), (3, 5)]
    else:
        assert found == [(2, 2)]


def test_a_JOIN_finds_a_Decimal_of_two_parts_by_an_index(tmp_path: Path) -> None:
    """The set holds an Int beside a Decimal. A SELECT around the comparison would hide it."""
    operands = (
        "table t:\n    union all a, b\n\n"
        "query a:\n    from orders\n    select id, v = price\n\n"
        "query b:\n    from orders\n    select id, v = id\n"
    )
    rows = ((1, 100, None, 0), (2, 250, None, 0), (3, None, None, 0))
    for number, (reader, want) in enumerate(
        (
            (
                "from t\n    inner join orders on orders.price == t.v\n"
                "    select orders.id, other = t.id",
                [(1, 1), (1, 1), (2, 2)],
            ),
            (
                "from orders\n    left join t on t.v == orders.price\n"
                "    select orders.id, other = t.id",
                [(1, 1), (1, 1), (2, 2), (3, None)],
            ),
            (
                "from orders\n    where any(x.v == orders.price for x in t)\n"
                "    select orders.id",
                [(1,), (2,)],
            ),
        )
    ):
        status, emitted = _emit(
            tmp_path / str(number),
            f"query result:\n    {reader}\n\n{operands}",
            sqlite.money_contract("integer"),
            sqlite.MONEY_HEADER,
        )
        assert status == "VERIFIED", emitted["blockers"]
        with sqlite3.connect(":memory:") as database:
            database.execute(
                "CREATE TABLE orders(id INTEGER, price INTEGER, rate, qty)"
            )
            database.executemany("INSERT INTO orders VALUES (?, ?, ?, ?)", rows)
            plan = list(database.execute(f"EXPLAIN QUERY PLAN {emitted['sql']}"))
            assert any("USING AUTOMATIC" in row[3] for row in plan), plan
            assert sorted(database.execute(emitted["sql"]), key=str) == want
