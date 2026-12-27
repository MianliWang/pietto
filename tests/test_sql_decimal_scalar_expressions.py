import json
import re
import sqlite3
from contextlib import closing
from dataclasses import replace
from decimal import Decimal
from fractions import Fraction
from pathlib import Path
from typing import Any

import pytest

import _pietto_cli_public as cli_public
import _pietto_harness_generated_forms as forms
import _pietto_sql_duckdb as duckdb_files
import _pietto_sql_emission_public as emission_public


@pytest.mark.parametrize(
    "expression",
    [
        "sum(price * amount)",
        "sum(amount * price)",
        "sum(-price)",
        "sum(+price)",
        "price * amount",
        "amount * price",
        "price * 2",
        "2 * price",
        "-price",
        "+price",
    ],
)
@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_decimal_product_and_sign_emit_single_file(
    expression: str, target: str, tmp_path: Path
) -> None:
    source = (
        "shape Order:\n"
        "    price: Decimal\n"
        "    discount: Decimal\n"
        "    amount: Int\n"
        "    tax: Int\n"
        "    score: Float\n"
        "    status: Text\n"
        f'source orders: Order = {target}.table("orders")\n'
        f"table result:\n    from orders\n    select:\n        value = {expression}\n"
    )
    run = cli_public.emit_sql(tmp_path, source, target, "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    artifacts = run.json["artifacts"]
    assert "\n".join(artifact["sql"] for artifact in artifacts)
    quote = '"' if target == "postgres" else "`"
    price, amount = f"{quote}price{quote}", f"{quote}amount{quote}"
    scalar_sql = {
        "price * amount": f"{price} * {amount}",
        "amount * price": f"{amount} * {price}",
        "+price": f"+{price}",
        "-price": f"-{price}",
    }
    if expression in scalar_sql:
        assert f"{scalar_sql[expression]} AS {quote}value{quote}" in artifacts[0]["sql"]


# One decimal place more than MySQL has.
_PAST_THIRTY = "0." + "0" * 30 + "1"

FIELDS = """shape Order:
    id: Int
    price: Decimal(12, 2)
    rate: Decimal(15, 2)
    wide: Decimal(38, 10)
    fine: Decimal(30, 20)
    huge: Decimal(50, 0)
    tiny: Decimal(18, 16)
    deep: Decimal(30, 24)
    long: Decimal(38, 28)
    plain: Decimal
    whole: Decimal(12, 0)
    amount: Int
    paid: Bool

"""


def _emit(root: Path, target: str, body: str) -> cli_public.Run:
    source = f'{FIELDS}source orders: Order = {target}.table("orders")\n\n{body}'
    return cli_public.emit_sql(root, source, target, "--format", "json")


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_selected_decimal_is_converted_to_its_one_type(
    target: str, tmp_path: Path
) -> None:
    """The types of `docs/language.md` (Decimal results), the same on both targets; None for a
    value that has its type as stored, or no declared digits."""
    types = {
        "price": None,
        "-price": None,
        "abs(price)": None,
        "price + 1": (13, 2),
        "price * 100": (15, 2),
        "price * amount": (31, 2),
        "price - rate": (16, 2),
        "rate * (1 - rate)": (31, 4),
        "rate * (1 - rate) * (1 + rate)": (38, 6),
        "round(price, 1)": (12, 1),
        "round(price, 4)": (14, 4),
        "round(price, -1)": (11, 0),
        "price if paid else 0": (12, 2),
        "coalesce(price, 0)": (12, 2),
        "coalesce(amount, price)": (21, 2),
        "coalesce(price, wide)": (38, 10),
        "nullif(price, 100)": (12, 2),
        "max(price, 0)": (12, 2),
        "price + plain": None,
        "price / rate": (24, 12),
        "price / amount": (22, 12),
        "amount / price": (33, 12),
        "price / 3 + 1": (23, 12),
        "price % rate": (12, 2),
        "price % amount": (12, 2),
        "avg(price)": (22, 12),
        # The 12 decimal places of the divisor can be digits before the point of the quotient.
        "avg(price) / avg(rate)": (34, 12),
        "avg(price) + 1": (23, 12),
        "round(price / rate, 2)": (14, 2),
        "round(price / amount * 100, 1)": (15, 1),
        "round(price / rate * 100, 1)": (16, 1),
        "round(avg(price), 2)": (12, 2),
        'round(price, 1, "half_even")': (12, 1),
        # A directed mode reaches the next power of ten.
        'round(price, -12, "ceiling")': (13, 0),
        "round(price, -12)": (11, 0),
        "plain / 2": None,
        "plain % 2": None,
        "avg(plain)": None,
    }
    checked = {"rate * (1 - rate) * (1 + rate)"}
    name = r"pg_catalog\.numeric" if target == "postgres" else "DECIMAL"
    for expression, digits in types.items():
        run = _emit(
            tmp_path,
            target,
            f"query q:\n    from orders\n    select v = {expression}\n",
        )
        assert (run.code, run.err) == (0, b""), (expression, run.out)
        sql = run.json["artifacts"][0]["sql"]
        # A CAST of MySQL would clamp a value that is wider than its type.
        guarded = target == "mysql" and expression in checked
        end = r" ERROR ON ERROR" if guarded else r"\)"
        close = rf" (?:AS|RETURNING) {name}\((\d+), (\d+)\){end}"
        outer = re.search(rf"CAST\(.*{close}\)? AS [\"`]v[\"`]", sql)
        found = outer and (int(outer[1]), int(outer[2]))
        assert found == digits, (expression, sql)
        assert ("JSON_VALUE(" in sql) == guarded, sql


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    ("body", "shown"),
    [
        ("    select id, v\n", True),
        ("    select id, r = v\n    order by id\n", True),
        ("    select id, r = v if paid else v\n", True),
        ("    group by paid\n    select paid, top = max(v)\n", True),
        ("    select id, top = min(v) window(partition by paid)\n", True),
        # PostgreSQL computes what costs little before the limit, so such a statement keeps all.
        ("    select id, r = v * 2\n    order by id\n    limit 3\n", True),
        ("    select id, r = v * 2\n", False),
        ("    select id, r = v if paid else 0.00001\n", False),
        ("    select id, big = v > 5\n", False),
        ("    where v > 1\n    select id\n    order by id\n", False),
        ("    group by paid\n    select paid, total = sum(v), mean = avg(v)\n", False),
        ("    select id, total = sum(v) window(partition by paid)\n", False),
    ],
)
def test_postgres_converts_a_step_only_where_a_result_shows_its_type(
    tmp_path: Path, target: str, mode: str, body: str, shown: bool
) -> None:
    """PostgreSQL computes a Decimal that fits its type exactly without the CAST to it."""
    source, digits = ("orders", "27") if mode == "file" else ("t", "30")
    text = (
        f"query step:\n    from {source}\n    select id, paid, v = price * rate\n\n"
        f"query q:\n    from step\n{body}"
    )
    if mode == "file":
        keyed = FIELDS.replace("Bool\n", "Bool\n    order_key = unique(id)\n")
        header = f'{keyed}source orders: Order = {target}.table("orders")\n\n'
        run = cli_public.emit_sql(tmp_path, header + text, target, "--format", "json")
        assert run.code == 0, run.out
        sql = next(a["sql"] for a in run.json["artifacts"] if a["name"] == "q")
    else:
        root = tmp_path / "project"
        document = _project(root, target, text)
        assert document["status"] == "VERIFIED", document
        encoded = json.dumps(document, ensure_ascii=False).encode()
        assert emission_public.decode_public(encoded) == document
        sql = document["sql"]
    comma = ", " if target == "postgres" or mode == "file" else ","
    written = f"({digits}{comma}4)" in sql
    assert written == (shown or target == "mysql"), sql


def test_a_decimal_total_is_converted_and_mysql_tests_one_past_its_type(
    tmp_path: Path,
) -> None:
    body = "query q:\n    from orders\n    select t = sum(price), w = sum(wide)\n"
    sql = [
        _emit(tmp_path, target, body).json["artifacts"][0]["sql"].split("\n")
        for target in ("postgres", "mysql")
    ]
    assert (
        'CAST(COALESCE(SUM("price"), 0) AS pg_catalog.numeric(31, 2)) AS "t"'
        in sql[0][1]
    )
    assert (
        'CAST(COALESCE(SUM("wide"), 0) AS pg_catalog.numeric(38, 10)) AS "w"'
        in sql[0][2]
    )
    assert "CAST(COALESCE(SUM(`price`), 0) AS DECIMAL(31, 2)) AS `t`" in sql[1][1]
    assert (
        "JSON_VALUE(CAST(COALESCE(SUM(`wide`), 0) AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(38, 10) ERROR ON ERROR) AS `w`"
    ) in sql[1][2]


INT_SUMS = """table g:
    from orders
    group by paid
    select:
        paid
        price = max(price)
        amount = max(amount)
        n = count()
        total = sum(amount)

table r:
    from orders
    select:
        price
        running = sum(amount) window(order by id)

table w:
    from g
    select:
        paid
        total
        value = price * total
        most = max(total, 5)

"""


def test_mysql_tests_a_decimal_that_reads_a_sum_of_ints(tmp_path: Path) -> None:
    """MySQL computes a `sum` of Ints as a DECIMAL, which can pass the 19 digits that the type
    counts for an Int: its CAST would clamp the value, without an error."""
    types = {
        ("g", "price * total"): ("31, 2", True),
        ("g", "total + price"): ("22, 2", True),
        ("g", "price - -total"): ("22, 2", True),
        ("g", "price * abs(total)"): ("31, 2", True),
        ("g", "price * (total * amount)"): ("31, 2", True),
        ("g", "price * (total - n)"): ("31, 2", True),
        ("g", "price * coalesce(amount, total)"): ("31, 2", True),
        ("g", "price * min(total, amount)"): ("31, 2", True),
        ("g", "-(price * total)"): ("31, 2", True),
        ("g", "price * total + 1"): ("32, 2", True),
        ("g", "round(price * total, 1)"): ("31, 1", True),
        ("g", "coalesce(price, total)"): ("21, 2", True),
        ("g", "price if paid else total"): ("21, 2", True),
        ("g", "max(price, total)"): ("21, 2", True),
        ("orders", "max(price) * sum(amount)"): ("31, 2", True),
        ("r", "price * running"): ("31, 2", True),
        ("w", "value * most"): ("38, 2", True),
        # A value that its type holds.
        ("g", "price * amount"): ("31, 2", False),
        ("g", "price * (n * n)"): ("31, 2", False),
        ("g", "price * n"): ("31, 2", False),
        ("g", "price * (total % amount)"): ("31, 2", False),
        ("g", "price * (total / 2)"): ("31, 2", False),
        ("g", "nullif(price, total)"): ("21, 2", False),
        # The column of `w` fails for a value past its type.
        ("w", "value + 1"): ("32, 2", False),
    }
    for (relation, expression), (digits, tested) in types.items():
        group = "    group by paid\n" if relation == "orders" else ""
        body = f"query q:\n    from {relation}\n{group}    select v = {expression}\n"
        run = _emit(tmp_path, "mysql", INT_SUMS + body)
        assert run.code == 0, (expression, run.out)
        sql = run.json["artifacts"][-1]["sql"].rpartition("\n)\n")[2]
        sql = sql or run.json["artifacts"][-1]["sql"]
        end = f"AS JSON), _utf8mb4'$' RETURNING DECIMAL({digits}) ERROR ON ERROR)"
        assert ((end if tested else f" AS DECIMAL({digits}))") + " AS `v`") in sql, sql
        assert sql.count("JSON_VALUE(") == tested, sql
        postgres = _emit(tmp_path, "postgres", INT_SUMS + body)
        assert f" AS pg_catalog.numeric({digits})) AS " in postgres.text, expression


def test_mysql_keeps_every_digit_of_a_decimal_that_reads_a_product_of_columns(
    tmp_path: Path,
) -> None:
    """A view can hold an Int column as a DECIMAL, a table as a BIGINT UNSIGNED: MySQL then
    computes a product of two past the 19 digits that the type counts, and the CAST has more."""
    body = """table a:
    from orders
    select:
        paid
        price
        whole
        n = amount * id
        x = price * (amount * id)

"""
    types = {
        ("orders", "price * (amount * id)"): (50, True),
        ("orders", "price * (-amount * id)"): (50, True),
        ("orders", "price + amount * id"): (41, True),
        ("orders", "coalesce(price, amount * id)"): (40, True),
        # A `/` of BIGINT UNSIGNED columns has up to 20 digits, but no more than its dividend.
        ("orders", "price * (amount * id / amount)"): (32, True),
        ("orders", "price * (amount / 2)"): (31, True),
        ("orders", "price * amount"): (31, True),
        ("orders", "coalesce(None + amount, price)"): (21, True),
        # MySQL stores 65 digits, and no type tests the total of an average.
        ("orders", "price * (amount * id * id)"): (31, False),
        ("orders", "price * (amount * id * 1000000000)"): (31, False),
        ("a", "price * n"): (50, True),
        ("a", "x + 1"): (51, True),
        ("a", "x - x"): (51, True),
    }
    for (relation, expression), (digits, cast) in types.items():
        query = f"query q:\n    from {relation}\n    select v = {expression}\n"
        run = _emit(tmp_path, "mysql", body + query)
        assert run.code == 0, (expression, run.out)
        sql = run.json["artifacts"][-1]["sql"].rpartition("\n)\n")[2]
        end = f"DECIMAL({digits}, 2)" + (")" if cast else " ERROR ON ERROR)")
        assert end + " AS `v`" in sql, sql
        assert sql.count("JSON_VALUE(") == (not cast), sql
    # 58 digits and 57.
    for factor, tested in (("10000000", True), ("1000000", False)):
        table = f"table b:\n    from orders\n    select paid, price, id, m = amount * {factor}\n\n"
        query = "query q:\n    from b\n    group by paid\n    select paid, v = avg(price * (m * id))\n"
        run = _emit(tmp_path, "mysql", table + query)
        assert run.code == 0, run.out
        assert ("SUM(JSON_VALUE(" in run.json["artifacts"][-1]["sql"]) == tested
    # MySQL's hash of an equality clamps to the wider of two types, and `x` passes its own.
    for value, bounds in (("x", True), ("price", False)):
        query = f"query q:\n    from orders\n    where any(o.{value} == orders.price for o in a)\n    select id\n"
        run = _emit(tmp_path, "mysql", body + query)
        assert run.code == 0, run.out
        assert (" <= " in run.json["artifacts"][-1]["sql"]) == bounds, run.out


@pytest.mark.parametrize(
    ("expression", "written"),
    [
        # MySQL's NULLIF has the type of its first value, an integer without the zero.
        ("nullif(amount, price) * id", "(NULLIF(`amount`, `price`) + 0.0) * `id`"),
        ("nullif(amount * id, price)", "(NULLIF((`amount` * `id`), `price`) + 0.0)"),
        ("nullif(amount, 1.5)", "(NULLIF(`amount`, 1.5) + 0.0)"),
        # No place more than the Decimal beside it has. MySQL gives a constant the type of an
        # integer column beside it, so that a zero in the NULLIF would be lost.
        (
            "nullif(100, whole) - 200",
            "(NULLIF(100, `whole`) + CAST(0 AS DECIMAL(1, 0))) - 200",
        ),
        # JSON_VALUE reads an integer past 2^63 - 1 as 2^64 less.
        (
            "Decimal(amount * id, 12, 0)",
            "JSON_VALUE(CAST(`amount` * `id` + 0.0 AS JSON)",
        ),
        ("Decimal(amount, 9, 2)", "JSON_VALUE(CAST(`amount` + 0.0 AS JSON)"),
        # An integer column can be declared as a Decimal without places.
        ("whole * huge", "JSON_VALUE(CAST(`whole` * `huge` + 0.0 AS JSON)"),
        ("nullif(whole, price) * whole", "(NULLIF(`whole`, `price`) + 0.0) * `whole`"),
        ("Decimal(whole, 12, 2)", "JSON_VALUE(CAST(`whole` + 0.0 AS JSON)"),
        ("nullif(whole, huge)", "NULLIF(`whole`, `huge`)"),
        # So has its ROUND.
        ("round(whole, 1) * whole", "(ROUND(`whole`, 1) + 0.0) * `whole`"),
        # The place of the zero counts: 57 digits need no test, and 58 do.
        (
            "round(whole, 1) * (amount * id * 100000)",
            "CAST((ROUND(`whole`, 1) + 0.0) * ((`amount` * `id`) * 100000) AS DECIMAL(57, 1))",
        ),
        (
            "round(whole, 1) * (amount * id * 1000000)",
            "JSON_VALUE(CAST((ROUND(`whole`, 1) + 0.0) * ((`amount` * `id`) * 1000000) AS JSON)",
        ),
        ("round(price, 1) * whole", "ROUND(`price`, 1) * `whole`"),
        # These have the type of a Decimal already.
        ("nullif(price, amount)", "NULLIF(`price`, `amount`)"),
        (
            "Decimal(price * amount, 12, 2)",
            "JSON_VALUE(CAST(`price` * `amount` AS JSON)",
        ),
        ("coalesce(amount, price)", "COALESCE(`amount`, `price`)"),
        ("price * wide", "JSON_VALUE(CAST(`price` * `wide` AS JSON)"),
        ("round(huge * price, 0)", "ROUND("),
    ],
)
def test_mysql_computes_no_decimal_as_an_integer(
    tmp_path: Path, expression: str, written: str
) -> None:
    """An integer past 64 bits fails, and one of UNSIGNED columns could come out 2^64 too small."""
    body = f"query q:\n    from orders\n    select v = {expression}\n"
    run = _emit(tmp_path, "mysql", body)
    assert run.code == 0, run.out
    sql = run.json["artifacts"][-1]["sql"]
    assert written in sql, sql
    assert sql.count(" + 0.0") == written.count(" + 0.0"), sql


def test_mysql_tests_a_value_of_group_keys(tmp_path: Path) -> None:
    body = """query q:
    from g
    where n > 1
    group by paid, price, total
    select:
        paid
        value = price * total
        rows = count()
    order by value

query kept:
    from g
    group by paid, price, total
    select:
        paid
        value = price * total
        rows = count()
    having paid
"""
    run = _emit(tmp_path, "mysql", INT_SUMS + body)
    assert run.code == 0, run.out
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    tested = "AS JSON), _utf8mb4'$' RETURNING DECIMAL(31, 2) ERROR ON ERROR)"
    assert f"JSON_VALUE(CAST(`price` * `total` {tested} AS `value`" in sql["q"]
    # After the HAVING, as each value that holds an aggregate.
    kept = f"JSON_VALUE(CAST(MIN(`price`) * MIN(`total`) {tested} AS `value`"
    assert kept in sql["kept"]


def test_mysql_tests_an_operation_only_where_it_cannot_compute_or_store_it(
    tmp_path: Path,
) -> None:
    body = """query q:
    from g
    where price * total > 3
    select paid
    order by price * total

query lost:
    from g
    where price * (total * total) > 3
    select paid

query added:
    from orders
    select value = sum(price * (amount * amount))

table joined:
    from orders
    left join g on orders.paid == g.paid
    where orders.id > 0
    select:
        id = orders.id
        value = orders.price * g.total

query read:
    from joined
    where value > 3
    select id

table kept:
    from g
    where n > 1
    select:
        paid
        value = price * total

query read_kept:
    from kept
    where value > 3
    select paid
"""
    run = _emit(tmp_path, "mysql", INT_SUMS + body)
    assert run.code == 0, run.out
    sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}
    # MySQL compares and sorts 50 digits as they are.
    assert "JSON_VALUE(" not in sql["q"]
    # It stores at most 65 and multiplies in nine groups of nine.
    assert (
        "JSON_VALUE(CAST(`price` * (`total` * `total`) AS JSON), _utf8mb4'$' "
        "RETURNING DECIMAL(31, 2) ERROR ON ERROR) > 3"
    ) in sql["lost"]
    # A product of two BIGINTs has at most 19 digits, so its SUM stays within 65.
    assert "SUM((`price` * (`amount` * `amount`)))" in sql["added"]
    # A row that the table leaves out fails nothing, though MySQL may test the value first: a
    # guard stands around the test, not in it.
    tested = "AS JSON), _utf8mb4'$' RETURNING DECIMAL(31, 2) ERROR ON ERROR)"
    product = "`orders`.`price` * `g`.`total`"
    assert (
        f"IF(`orders`.`id` > 0, JSON_VALUE(CAST({product} {tested}, "
        f"CAST(({product}) * 0 AS DECIMAL(31, 2)))"
    ) in sql["read"]
    assert (
        f"CASE WHEN (`n` > 1) THEN JSON_VALUE(CAST(`price` * `total` {tested} ELSE NULL"
    ) in sql["read_kept"]


NAMED = {
    # An Int literal that is written in the operation counts its digits, a sign none.
    "{m} + 5": (13, 2),
    "{m} * -5": (13, 2),
    "coalesce({m}, -5)": (12, 2),
    "{m} if paid else -(5)": (12, 2),
    "nullif({m}, +5)": (12, 2),
    # One that is read by a name has the 19 digits of its type.
    "{m} + k": (22, 2),
    "{m} + -k": (22, 2),
    "+k * {m}": (31, 2),
    "coalesce({m}, -k)": (21, 2),
    "{m} if paid else k": (21, 2),
    "max({m}, k)": (21, 2),
    "nullif({m}, -k)": (21, 2),
    "round({m} + k, 1)": (22, 1),
    "{m} * j": (31, 2),
    "coalesce({m}, -j)": (21, 2),
}


@pytest.mark.parametrize(
    ("target", "project"),
    (
        ("postgres", False),
        ("mysql", False),
        ("postgres", True),
        ("mysql", True),
        ("duckdb", True),
    ),
)
def test_a_literal_read_by_a_name_has_the_digits_of_its_type(
    tmp_path: Path, target: str, project: bool
) -> None:
    """One type on every target, in a project and in a single file, also for a literal
    column of an earlier relation."""
    money = "amount" if project else "price"
    items = [text.format(m=money) for text in NAMED]
    body = (
        f"table o:\n    from {'t' if project else 'orders'}\n"
        f"    select id, {money}, paid, j = 7\n\n"
        "query q:\n    from o\n    let k = 5\n    select:\n"
        + "".join(f"        v{n} = {text}\n" for n, text in enumerate(items))
    )
    found: list[tuple[int, int]]
    if project:
        document = _project(tmp_path / target, target, body)
        found = [
            (domain["precision"], domain["scale"])
            for domain in (c["representation"]["domain"] for c in document["columns"])
        ]
    else:
        run = _emit(tmp_path, target, body)
        assert (run.code, run.err) == (0, b""), run.out
        sql = {item["name"]: item["sql"] for item in run.json["artifacts"]}["q"]
        name = r"pg_catalog\.numeric" if target == "postgres" else "DECIMAL"
        close = re.findall(rf" AS {name}\((\d+), (\d+)\)\) AS [\"`]v\d+[\"`]", sql)
        found = [(int(precision), int(scale)) for precision, scale in close]
    assert dict(zip(items, found, strict=True)) == {
        text: digits for text, digits in zip(items, NAMED.values(), strict=True)
    }


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_value_of_a_constant_changes_no_decimal_type(
    tmp_path: Path, target: str
) -> None:
    path = cli_public.source(
        tmp_path,
        f"bound: Int = 5\n\n{FIELDS}"
        f'source orders: Order = {target}.table("orders")\n\n'
        "query q:\n    from orders\n"
        "    select a = price + bound, b = coalesce(price, -bound), c = fine * bound\n",
    )
    texts = []
    for value in ("5", "-1234567", "9223372036854775807"):
        run = cli_public.run(
            "emit-sql",
            path,
            *("--dialect", target, "--format", "json", "--set", f"bound={value}"),
        )
        assert (run.code, run.err) == (0, b""), (value, run.out)
        text = run.json["artifacts"][0]["sql"].replace(value, "BOUND")
        # MySQL subtracts a constant below zero from 0.
        text = text.replace("CAST(0 AS SIGNED) - (BOUND)", "-BOUND")
        texts.append(text.replace("(BOUND)", "BOUND"))
    assert len(set(texts)) == 1, texts
    close = "pg_catalog.numeric" if target == "postgres" else "DECIMAL"
    assert all(f" AS {close}({p}, 2))" in texts[0] for p in (22, 21))


def test_a_decimal_past_its_decimal_places_is_refused(tmp_path: Path) -> None:
    """Past 38 decimal places at check; on MySQL also past 30, and a product whose
    digits need more than nine words of nine, where MySQL drops places."""

    def refused(target: str, expression: str) -> list[tuple[str, str]]:
        body = f"query q:\n    from orders\n    select id, v = {expression}\n"
        run = _emit(tmp_path, target, body)
        return [(d["code"], d["message"]) for d in run.json["diagnostics"]]

    past = (
        "Invalid Decimal scale: the exact result needs 40 decimal places; "
        "at most 38: round an operand first, round(x, n), such as round(a * b, 12) * c"
    )
    for target in ("postgres", "mysql"):
        assert refused(target, "fine * fine") == [("PIE-S2116", past)]
        run = _emit(
            tmp_path, target, "query q:\n    from orders\n    select v = fine * fine\n"
        )
        (diagnostic,) = run.json["diagnostics"]
        assert diagnostic["suggestion"] == "round an operand first, round(x, n)"
        assert refused(target, "round(fine, 10) * fine") == []
        # A quotient has the places of its finer operand, so it passes no limit that they keep.
        assert refused(target, "price / round(fine, 27)") == []
    # Of a quotient and an average only the places can be fewer, and only where that is enough.
    fewer = "round an operand first, round(x, n), or keep fewer places, round(a / b, 6)"
    for expression, reason in (
        ("tiny * tiny", "MySQL holds at most 30 decimal places: this `*` needs 32"),
        ("wide * wide * wide", "nine words of nine digits"),
        ("fine * tiny / price", "30 decimal places: this quotient needs 36"),
        ("wide / round(fine, 27)", fewer),
        # MySQL keeps the whole words of a value that it computed.
        ("huge - huge + round(fine, 28)", "nine words of nine digits"),
        # MySQL refuses a type with more (1425).
        *(
            (text.format(_PAST_THIRTY), f"30 decimal places: this {form} needs 31")
            for text, form in (
                ("fine + {}", "`+`"),
                ("coalesce(fine, {})", "`coalesce`"),
                ("nullif({}, fine)", "`nullif`"),
                ("max(fine, {})", "conditional, `max` or `min`"),
                ("fine if amount > 1 else {}", "conditional, `max` or `min`"),
                ("coalesce(fine, {}) > 0", "`coalesce`"),
                ("Decimal(fine, 40, 31)", "`Decimal(...)`"),
            )
        ),
    ):
        assert refused("postgres", expression) == []
        ((code, message),) = refused("mysql", expression)
        assert code == "PIE-B1000" and reason in message
    # A number that MySQL reads as it is written has no type to pass.
    past = "0.0000000000000000000000000000001"
    assert refused("mysql", f"price > {past}") == []
    assert refused("mysql", f"round(price / {past}, 3)") == []
    ((code, message),) = refused("mysql", f"(price > {past}) == (id > 1)")
    assert code == "PIE-B1000" and message.endswith(
        "30 decimal places: a number of this comparison has 31"
    )
    assert refused("mysql", _PAST_THIRTY) == []
    window = (
        "shape Order:\n    id: Int\n    fine: Decimal(30, 20)\n    key = unique(id)\n\n"
        'source orders: Order = mysql.table("orders")\n\n'
        "query q:\n    from orders\n    select:\n        id\n"
        f"        v = lag(fine, 1, {_PAST_THIRTY}) window(order by id)\n"
    )
    run = cli_public.emit_sql(tmp_path, window, "mysql", "--format", "json")
    (error,) = run.json["diagnostics"]
    assert (
        "at most 30 decimal places: a value of this relation has 31" in error["message"]
    )


def _values(root: Path, target: str, *expressions: str) -> list[str]:
    items = "".join(f"        v{k} = {text}\n" for k, text in enumerate(expressions))
    run = _emit(root, target, f"query q:\n    from orders\n    select:\n{items}")
    assert (run.code, run.err) == (0, b""), run.out
    lines = run.json["artifacts"][0]["sql"].split("\n")
    return [
        re.sub(r" AS [\"`]v\d[\"`],?$", "", line.strip())
        for line in lines
        if re.search(r" AS [\"`]v\d[\"`],?$", line)
    ]


def test_a_quotient_and_an_average_are_rounded_once_from_the_exact_value(
    tmp_path: Path,
) -> None:
    """MySQL cuts its quotient at a word of nine decimal places, at or past those of the
    dividend, so its ROUND reads enough of it; no target's own rounding is in the SQL."""
    expressions = (
        "price / rate",
        "round(100 * price / amount, 1)",
        "round(avg(price), 2)",
        "price % rate",
    )
    assert _values(tmp_path, "postgres", *expressions[:2], expressions[3]) == [
        'CAST(round(div(("price" * 10000000000000), "rate") * 0.0000000000001, 12) '
        "AS pg_catalog.numeric(24, 12))",
        'CAST(round(div(((100 * "price") * 100), CAST("amount" AS pg_catalog.numeric)) '
        "* 0.01, 1) AS pg_catalog.numeric(15, 1))",
        'CAST(mod("price", "rate") AS pg_catalog.numeric(12, 2))',
    ]
    zero = (
        "CASE WHEN {} = 0 THEN CAST(9223372036854775807 AS SIGNED) + "
        "CAST(2 AS SIGNED) ELSE "
    )
    assert _values(tmp_path, "mysql", *expressions[:2], expressions[3]) == [
        f"CAST({zero.format('`rate`')}ROUND((`price` + 0.0000000000000) / `rate`, 12) END "
        "AS DECIMAL(24, 12))",
        f"CAST({zero.format('`amount`')}ROUND(((100 * `price`) + 0.00) / "
        "CAST(`amount` AS DECIMAL(19, 0)), 1) END AS DECIMAL(15, 1))",
        f"CAST({zero.format('`rate`')}MOD(`price`, `rate`) END AS DECIMAL(12, 2))",
    ]
    assert _values(tmp_path, "postgres", expressions[2]) == [
        'CAST(round(div((SUM("price") * 1000), COUNT("price")) * 0.001, 2) '
        "AS pg_catalog.numeric(12, 2))"
    ]
    assert _values(tmp_path, "mysql", expressions[2]) == [
        "CAST(ROUND((SUM(`price`) + 0.000) / COUNT(`price`), 2) AS DECIMAL(12, 2))"
    ]


def test_a_round_over_a_bare_decimal_is_exact_on_postgresql_alone(
    tmp_path: Path,
) -> None:
    """The exact form reads the places of the result, never those of the operands; a value
    that the `round` does not take as one fraction keeps the target's own quotient."""
    rows = {
        "round(plain / price, 2)": 'round(div(("plain" * 1000), "price") * 0.001, 2)',
        "round(100 * plain / amount - 1, 0)": 'round(div((((100 * "plain") - '
        '1 * CAST("amount" AS pg_catalog.numeric)) * 10), '
        'CAST("amount" AS pg_catalog.numeric)) * 0.1, 0)',
        "round(plain / price, -2)": 'round(div("plain", ("price" * 10)) * 10, -2)',
        "round(plain, 2)": 'round("plain", 2)',
        "round(coalesce(plain / 2, 0), 2)": 'round(COALESCE(("plain" / 2), 0), 2)',
        "plain / 2": '"plain" / 2',
    }
    totals = {
        "round(avg(plain), 2)": 'round(div((SUM("plain") * 1000), COUNT("plain")) * 0.001, 2)',
        "avg(plain)": 'AVG("plain")',
    }
    for group in (rows, totals):
        assert _values(tmp_path, "postgres", *group) == list(group.values())
    assert _values(tmp_path, "mysql", *rows) == [
        "ROUND((`plain` / `price`), 2)",
        "ROUND((((100 * `plain`) / `amount`) - 1), 0)",
        "ROUND((`plain` / `price`), (-2))",
        "ROUND(`plain`, 2)",
        "ROUND(COALESCE((`plain` / 2), 0), 2)",
        "`plain` / 2",
    ]
    assert _values(tmp_path, "mysql", *totals) == [
        "ROUND(AVG(`plain`), 2)",
        "AVG(`plain`)",
    ]


def test_mysql_tests_what_can_be_none_before_a_zero_divisor(tmp_path: Path) -> None:
    """None over zero is None, so the dividend is tested where it can be None, and a
    divisor whose literal shows that it is not zero needs no test."""
    text = FIELDS.replace("rate: Decimal(15, 2)", "rate: Decimal(15, 2) | None")
    source = f'{text}source orders: Order = mysql.table("orders")\n\n'
    body = (
        "query q:\n    from orders\n"
        "    select a = rate / price, b = rate / 4, c = rate / 1.5\n"
    )
    run = cli_public.emit_sql(tmp_path, source + body, "mysql", "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    sql = run.json["artifacts"][0]["sql"]
    assert "CASE WHEN `rate` IS NOT NULL AND `price` = 0 THEN " in sql
    assert (
        "CAST(ROUND((`rate` + 0.0000000000000) / CAST(4 AS DECIMAL(19, 0)), 12) " in sql
    )
    assert "CAST(ROUND((`rate` + 0.0000000000000) / 1.5, 12) " in sql


def test_each_rounding_mode_has_its_own_step(tmp_path: Path) -> None:
    modes = ("toward_zero", "half_even", "away_from_zero", "floor", "ceiling")
    values = [f'round(price / rate, 1, "{mode}")' for mode in modes]
    values += [
        'round(price, 1, "toward_zero")',
        'round(price, 1, "half_away_from_zero")',
    ]
    postgres = _values(tmp_path, "postgres", *values)
    mysql = _values(tmp_path, "mysql", *values)
    for found in (postgres, mysql):
        assert len(set(found)) == len(values), found
    assert postgres[0] == (
        'CAST((div(("price" * 10), "rate")) * 0.1 AS pg_catalog.numeric(13, 1))'
    )
    assert "ELSE TRUNCATE((`price` + 0.00) / `rate`, 1) END" in mysql[0]
    assert postgres[5:] == [
        'CAST(trunc("price", 1) AS pg_catalog.numeric(12, 1))',
        'CAST(round("price", 1) AS pg_catalog.numeric(12, 1))',
    ]
    assert mysql[5:] == [
        "CAST(TRUNCATE(`price`, 1) AS DECIMAL(12, 1))",
        "CAST(ROUND(`price`, 1) AS DECIMAL(12, 1))",
    ]
    # Only the half-even step asks whether the quotient is odd.
    assert [" 2) <> 0" in text for text in postgres[:5]] == [
        mode == "half_even" for mode in modes
    ]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_named_quotient_is_rounded_before_it_is_read(
    tmp_path: Path, target: str
) -> None:
    """A `let` name holds the rounded value, in a single file as in a project."""
    body = "query q:\n    from orders\n{}    select v = round({}, 2)\n"
    named, fused = (
        _emit(tmp_path, target, body.format(*parts)).json
        for parts in (("    let r = price / rate\n", "r"), ("", "price / rate"))
    )
    assert [d["code"] for d in named["diagnostics"]] == ["PIE-S2115"]
    assert fused["diagnostics"] == []
    step = (
        " * 0.0000000000001, 12)"
        if target == "postgres"
        else "0.0000000000000) / `rate`, 12)"
    )
    assert step in named["artifacts"][0]["sql"]
    assert step not in fused["artifacts"][0]["sql"]


def _places(target: str, sql: str) -> list[int]:
    """The decimal places of each rounding step, once for each on MySQL, which writes an
    operand again."""
    if target == "postgres":
        return [int(places) for places in re.findall(r"\* 0\.0*1, (\d+)\)", sql)]
    zeros = re.findall(r"\+ 0\.(0+)\) / ", sql)
    return sorted({len(text) - 1 for text in zeros})


@pytest.mark.parametrize("mode", ["file", "project"])
@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_an_average_counts_as_an_operand_with_its_own_decimal_places(
    tmp_path: Path, target: str, mode: str
) -> None:
    """An average has 12 decimal places or those of its values, and its quotient as many, in a
    file as in a project."""
    for name, (expression, places, digits) in enumerate(
        (
            ("avg(price) / avg(rate)", [12, 12, 12], 12),
            ("avg(price) / 7", [12, 12], 12),
            ("avg(fine) / 7", [20, 20], 20),
            ("sum(price) / avg(rate)", [12, 12], 12),
            ("round(avg(price) / avg(rate), 8)", [12, 12, 12], 8),
            ("round(avg(price), 1) / 7", [1, 12], 12),
        )
    ):
        if mode == "project":
            body = f"query q:\n    from t\n    select v0 = {expression}\n"
            fields = (*_PROJECT_FIELDS, ("fine", "Decimal(30, 20)", False))
            sql = _project(tmp_path / str(name), target, body, fields)["sql"]
        else:
            (sql,) = _values(tmp_path, target, expression)
        found = _places(target, sql)
        assert found == (places if target == "postgres" else sorted(set(places))), sql
        assert re.search(
            rf", ?{digits}\)( ERROR ON ERROR)?\)?( AS [\"`]v0[\"`]|$)", sql, re.M
        ), sql


def test_mysql_holds_the_average_of_a_value_of_many_decimal_places(
    tmp_path: Path,
) -> None:
    """An average and its quotient keep the 24 places of their values, within MySQL's 30; its
    product with a value of 16 has 36."""
    assert _places("mysql", _values(tmp_path, "mysql", "avg(deep)")[0]) == [24]
    assert _places("mysql", _values(tmp_path, "mysql", "round(avg(deep), 24)")[0]) == [
        24
    ]
    assert _places(
        "mysql", _values(tmp_path, "mysql", "round(avg(deep), 6) / 7")[0]
    ) == [
        6,
        12,
    ]
    assert _places("mysql", _values(tmp_path, "mysql", "avg(deep) / 7")[0]) == [24]
    assert _values(tmp_path, "postgres", "avg(fine) * max(tiny)")
    body = "query q:\n    from orders\n    select v = avg(fine) * max(tiny)\n"
    ((code, message),) = [
        (d["code"], d["message"])
        for d in _emit(tmp_path, "mysql", body).json["diagnostics"]
    ]
    assert code == "PIE-B1000"
    assert "MySQL holds at most 30 decimal places: this `*` needs 36" in message


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_product_of_quotients_names_the_product_to_round_first(
    tmp_path: Path, target: str
) -> None:
    """Each quotient has 12 decimal places and a product adds them up: MySQL holds two and
    PostgreSQL three."""

    def codes(expression: str) -> list[tuple[str, str]]:
        run = _emit(
            tmp_path,
            target,
            f"query q:\n    from orders\n    select v = {expression}\n",
        )
        return [(d["code"], d["message"]) for d in run.json["diagnostics"]]

    q = "(price / rate)"
    held = {"postgres": 3, "mysql": 2}[target]
    assert codes(" * ".join([q] * held)) == []
    ((code, message),) = codes(" * ".join([q] * (held + 1)))
    assert code == {"postgres": "PIE-S2116", "mysql": "PIE-B1000"}[target]
    assert message.endswith("round(x, n), such as round(a * b, 12) * c")
    # The way that it names compiles, with the warning of a value that is rounded twice.
    way = " * ".join([f"round({q} * {q}, 12)", *[q] * (held - 1)])
    assert [code for code, _ in codes(way)] == ["PIE-S2115"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_group_key_takes_a_quotient_inside_another_expression(
    tmp_path: Path, target: str
) -> None:
    """The key is rounded to its type, and MySQL gets the type too: it would clamp a stored
    value of the digits that its own `/` declares."""
    step = {
        "postgres": '(round(div(("price" * 10000000000000), "rate") * 0.0000000000001, 12)',
        "mysql": "ROUND((`price` + 0.0000000000000) / `rate`, 12) END AS DECIMAL(24, 12))",
    }[target]
    for key in (
        "price / rate",
        "price / rate + 1",
        "100 * (price / rate)",
        "-(price / rate)",
        "abs(price / rate)",
        "coalesce(price / rate, 0)",
        "price / rate if paid else 0",
    ):
        body = f"    let k = {key}\n    group by k\n    select k, n = count()\n"
        run = _emit(tmp_path, target, f"query q:\n    from orders\n{body}")
        assert (run.code, run.json["diagnostics"]) == (0, []), (key, run.out)
        sql = run.json["artifacts"][0]["sql"]
        grouped = sql.partition("GROUP BY")[2]
        assert step.lstrip("(" if key == "price / rate" else "") in grouped, (key, sql)


def test_a_named_quotient_keeps_more_than_thirty_decimal_places(tmp_path: Path) -> None:
    """The digits that `round` takes in a program are limited, and those of a type are not."""
    body = "query q:\n    from orders\n{}    select id, v = {}\n"
    named, written = (
        _emit(tmp_path, "postgres", body.format(*parts))
        for parts in (("    let r = long / price\n", "r"), ("", "long / price"))
    )
    assert (named.code, written.code) == (0, 0), named.out
    assert named.json["artifacts"][0]["sql"] == written.json["artifacts"][0]["sql"]


def test_a_converted_group_key_is_read_through_an_aggregate_on_mysql(
    tmp_path: Path,
) -> None:
    """A converted key is no longer the whole key, which MySQL's ONLY_FULL_GROUP_BY
    refuses beside it."""
    body = (
        "query q:\n    from orders\n    let k = price * 2\n    group by k\n"
        "    select k, n = count()\n"
    )
    mysql, postgres = (
        _emit(tmp_path, target, body).json["artifacts"][0]["sql"]
        for target in ("mysql", "postgres")
    )
    assert "CAST(MIN(`price` * 2) AS DECIMAL(13, 2)) AS `k`" in mysql
    assert 'CAST("price" * 2 AS pg_catalog.numeric(13, 2)) AS "k"' in postgres


_PROJECT_FIELDS = (
    ("id", "Int", False),
    ("price", "Decimal(15, 2)", False),
    ("rate", "Decimal(15, 2)", False),
    ("tax", "Decimal(15, 2)", True),
    ("amount", "Decimal(12, 2)", False),
    ("n", "Int", True),
    ("paid", "Bool", False),
)


def _project(
    root: Path,
    target: str,
    body: str,
    fields: tuple[tuple[str, str, bool], ...] = _PROJECT_FIELDS,
) -> dict[str, Any]:
    from pietto.compiler import compile_sql

    case = replace(
        forms.generate(0, "narrow"),
        fields=fields,
        where=None,
        items=(("id", ("field", "id")),),
        order=(),
    )
    if target == "duckdb":
        root = duckdb_files.generated_project(root, case)
    else:
        root.mkdir()
        for name, text in forms.project_files(case, target).items():
            (root / name).write_text(text, encoding="utf-8")
    module = root / "main.pietto"
    header = module.read_text(encoding="utf-8").partition("query q:")[0]
    module.write_text(header + body, encoding="utf-8")
    emission = compile_sql(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    document = json.loads(emission.document)
    assert emission.status == "VERIFIED", document
    return document


@pytest.mark.parametrize(
    ("test", "number"),
    [
        ("total > k", " > 0.5"),
        ("k < total and id > 1", "0.5 < "),
        ('total != Decimal("1.5")', " <> 1.5"),
    ],
)
@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_having_reads_a_decimal_constant(
    tmp_path: Path, target: str, test: str, number: str
) -> None:
    from pietto.compiler import compile_all_sql

    source = (
        "shape Order:\n    id: Int\n    price: Decimal(12, 2)\n\n"
        f'source orders: Order = {target}.table("orders")\n\n'
    )
    clause = "    group by id\n    select id, total = sum(price)\n    having {}\n"
    constant = "k: Decimal(3, 1) = 0.5\n\n"
    result = cli_public.emit_sql(
        tmp_path,
        source + constant + "query q:\n    from orders\n" + clause.format(test),
        target,
        "--format",
        "json",
    ).json
    # No warning says that the SQL would be refused.
    assert result["diagnostics"] == []
    assert number in result["artifacts"][0]["sql"]

    root = tmp_path / "joined"
    joined = (
        "    from t\n    inner join u on u.id == t.id\n    group by t.id\n"
        "    select id = t.id, total = sum(u.price)\n    having total > k\n"
    )
    _project(root, target, f"{constant}query q:\n{joined}")
    root = tmp_path / "project"
    body = "    from t\n" + clause.format(test)
    _project(
        root,
        target,
        f"{constant}query q:\n{body}\ncheck rule:\n{body}    ensure id > 0\n",
    )
    assert cli_public.run("check", "--project", str(root)).code == 0
    rule = compile_all_sql(
        root, kind="check", dialect=target, emission_contract="contract.json"
    )
    assert rule.status == "VERIFIED", rule.document


@pytest.mark.parametrize(
    ("target", "mode"),
    [
        ("postgres", "file"),
        ("mysql", "file"),
        ("postgres", "project"),
        ("mysql", "project"),
        ("duckdb", "project"),
    ],
)
def test_a_quotient_and_an_average_have_twelve_places_or_those_of_a_finer_operand(
    tmp_path: Path, target: str, mode: str
) -> None:
    """The one rule of `docs/language.md` (Decimal results) in each mode and engine."""
    rule = {0: 12, 2: 12, 6: 12, 12: 12, 13: 13, 18: 18, 30: 30, 37: 37}
    if target == "mysql":
        # MySQL holds no column of more than 30 decimal places.
        del rule[37]
    fields = tuple((f"d{scale}", f"Decimal(38, {scale})", False) for scale in rule)
    text = "".join(f"    {name}: {kind}\n" for name, kind, _ in fields)
    # DuckDB takes no divisor of more than 19 decimal places.
    divisors = {scale: places for scale, places in rule.items() if scale <= 18}
    for number, (form, scales) in enumerate(
        (("d{} / 3", rule), ("3 / d{}", divisors), ("avg(d{})", rule))
    ):
        items = "".join(f"        v{k} = {form.format(k)}\n" for k in scales)
        body = f"query q:\n    from t\n    select:\n{items}"
        if mode == "project":
            fields_of = (("id", "Int", False), *fields)
            document = _project(tmp_path / str(number), target, body, fields_of)
            columns = zip(scales, document["columns"], strict=True)
            found = {
                scale: column["logical_type"]["parameters"]["scale"]
                for scale, column in columns
            }
        else:
            source = f'shape T:\n{text}\nsource t: T = {target}.table("t")\n\n{body}'
            run = cli_public.emit_sql(tmp_path, source, target, "--format", "json")
            assert (run.code, run.err) == (0, b""), run.out
            # MySQL returns an average that may be too wide by a checked JSON_VALUE.
            typed = r", (\d+)\)(?: ERROR ON ERROR)?\) AS [\"`]v(\d+)[\"`]"
            pairs = re.findall(typed, run.json["artifacts"][0]["sql"])
            found = {int(scale): int(places) for places, scale in pairs}
        assert found == scales, form


@pytest.mark.parametrize("target", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "condition",
    [
        "price in (1, None)",
        "price not in (n, None, amount)",
        "coalesce(None, n, price) == amount",
    ],
)
def test_a_none_beside_decimals_and_ints_can_be_executed(
    tmp_path: Path, target: str, condition: str
) -> None:
    """The `None` has the one type of the others, for the compiled query too."""
    from pietto.execution import compile_query

    root = tmp_path / "project"
    body = f"query q:\n    from t\n    where {condition}\n    select id\n"
    _project(root, target, body)
    query = compile_query(
        root,
        module="main.pietto",
        kind="query",
        name="q",
        dialect=target,
        emission_contract="contract.json",
    )
    assert query.emission is not None
    assert json.loads(query.emission)["status"] == "VERIFIED"


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb"])
def test_a_project_decimal_has_the_type_of_a_single_file(
    tmp_path: Path, target: str
) -> None:
    types = {
        "amount": (12, 2),
        "amount + 1": (13, 2),
        "amount * n": (31, 2),
        "price * (1 - rate)": (31, 4),
        "price * (1 - rate) * (1 + tax)": (38, 6),
        "round(amount, 1)": (12, 1),
        "round(amount, 3)": (13, 3),
        "amount if paid else 0": (12, 2),
        "coalesce(tax, amount, 0)": (15, 2),
        "max(amount, n)": (21, 2),
        "nullif(price, 100)": (15, 2),
        "amount / price": (24, 12),
        "amount / n": (22, 12),
        "tax / 3 + 1": (26, 12),
        "amount % price": (12, 2),
        "round(100 * amount / price, 1)": (16, 1),
        "round(tax / amount, 2)": (17, 2),
        'round(amount, 1, "half_even")': (12, 1),
        'round(amount / price, 1, "floor")': (13, 1),
    }
    items = "".join(f"        v{k} = {text}\n" for k, text in enumerate(types))
    document = _project(
        tmp_path / target,
        target,
        "query q:\n    from t\n"
        "    where amount > price and tax in (0, 1, n) and 1 <= amount <= 5 and rate < 2\n"
        "    select:\n" + items,
    )
    found = {}
    for text, column in zip(types, document["columns"], strict=True):
        assert column["logical_type"]["name"] == "Decimal"
        assert column["representation"]["domain"]["kind"] == "decimal"
        digits = [
            (part["precision"], part["scale"])
            for part in (
                column["logical_type"]["parameters"],
                column["representation"]["storage"],
                column["representation"]["domain"],
            )
        ]
        assert len(set(digits)) == 1, column
        found[text] = digits[0]
    assert found == types


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_replay_derives_each_decimal_type_its_conversion_and_its_guard(
    tmp_path: Path, target: str
) -> None:
    document = _project(
        tmp_path / target,
        target,
        "query q:\n    from t\n"
        "    select id, a = amount + 1, b = price * (1 - rate) * (1 + tax)\n",
    )
    encoded = json.dumps(document, ensure_ascii=False)
    assert emission_public.decode_public(encoded.encode()) == document
    evidence = '{"overflow": "target_checked_decimal_overflow"}'
    assert encoded.count(evidence) == 1
    name = "pg_catalog.numeric" if target == "postgres" else "DECIMAL"
    comma = ", " if f"{name}(13, 2)" in document["sql"] else ","
    changes = [
        # The type that MySQL gave before: 20 digits for a CAST AS SIGNED.
        ('"precision": 13', '"precision": 23'),
        (f"{name}(13{comma}2)", f"{name}(23{comma}2)"),
        (f"{name}(38{comma}6)", f"{name}(38{comma}5)"),
        (evidence, "{}"),
    ]
    if target == "mysql":
        changes += [("RETURNING DECIMAL(38,6)", "RETURNING DECIMAL(38,5)")]
        changes += [(" ERROR ON ERROR)", " NULL ON ERROR)")]
    for before, after in changes:
        assert before in encoded, before
        with pytest.raises(ValueError):
            emission_public.decode_public(encoded.replace(before, after).encode())


_QUOTIENTS = (
    "query q:\n    from t\n    select:\n        id\n"
    "        share = amount / price\n"
    "        rest = amount % price\n"
    '        even = round(amount / price, 1, "half_even")\n'
    "        mean = avg(tax) window(partition by id)\n"
)


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_the_replay_derives_each_quotient_remainder_and_average(
    tmp_path: Path, target: str
) -> None:
    document = _project(tmp_path / target, target, _QUOTIENTS)
    encoded = json.dumps(document, ensure_ascii=False)
    assert emission_public.decode_public(encoded.encode()) == document
    evidence = '{"overflow": "target_checked_decimal_division"}'
    changes = [
        # The types of the quotient, the remainder and the average.
        ('"precision": 24, "scale": 12', '"precision": 24, "scale": 11'),
        ('"precision": 12, "scale": 2', '"precision": 13, "scale": 2'),
        ('"precision": 25, "scale": 12', '"precision": 27, "scale": 12'),
        (evidence, "{}"),
        *{
            "postgres": [
                ("10000000000000)", "1000000000000)"),
                ("* 0.0000000000001, 12)", "* 0.0000000000001, 11)"),
                ("CAST(mod(", "CAST(div("),
                ("COUNT(", "SUM("),
                ("numeric(24, 12)", "numeric(24, 11)"),
                (", 2) <> 0", ", 2) = 0"),
            ],
            "mysql": [
                # A quotient of its exact digits only is rounded by a session variable.
                (" + 0.0000000000000) /", ") /"),
                (" + 0.0000000000000) /", " + 0.000000000000) /"),
                (", 12) END", ", 11) END"),
                # A zero divisor that raises nothing, and one that is another failure.
                ("`c1` = 0 THEN", "`c1` = 1 THEN"),
                ("CAST(2 AS SIGNED)", "CAST(3 AS SIGNED)"),
                ("COUNT(", "SUM("),
                (", 2) <> 0", ", 2) = 0"),
            ],
        }[target],
    ]
    for before, after in changes:
        assert before in encoded, before
        with pytest.raises(ValueError):
            emission_public.decode_public(encoded.replace(before, after).encode())


@pytest.mark.parametrize(
    ("expression", "postgres", "mysql"),
    [
        ("0.00001", "0.00001", "0.00001"),
        ("-12.50", "-12.50", "-12.50"),
        (
            "price * 0.0001",
            'CAST("price" * 0.0001 AS pg_catalog.numeric(16, 6))',
            "CAST(`price` * 0.0001 AS DECIMAL(16, 6))",
        ),
        (
            "score * 1.1",
            "\"score\" * CAST('1.1' AS pg_catalog.float8)",
            "`score` * 1.1e0",
        ),
        (
            "score + 1",
            "\"score\" + CAST('1.0' AS pg_catalog.float8)",
            "`score` + 1.0e0",
        ),
        (
            "price > score",
            'CAST("price" AS double precision) > "score"',
            "CAST(`price` AS DOUBLE) > `score`",
        ),
    ],
)
def test_a_literal_is_written_with_its_digits_or_as_binary64(
    expression: str, postgres: str, mysql: str, tmp_path: Path
) -> None:
    for target, expected in (("postgres", postgres), ("mysql", mysql)):
        run = cli_public.emit_sql(
            tmp_path,
            "shape Order:\n    price: Decimal(12, 2)\n    score: Float\n"
            f'source orders: Order = {target}.table("orders")\n'
            f"table result:\n    from orders\n    select value = {expression}\n",
            target,
            "--format",
            "json",
        )
        assert (run.code, run.err) == (0, b""), run.out
        assert f"    {expected} AS " in run.json["artifacts"][0]["sql"]


def test_a_constant_is_computed_exactly_and_written_with_its_type(
    tmp_path: Path,
) -> None:
    # A quotient has twelve decimal places, and one inside `round` is exact there too.
    expressions = (
        "2.0 / 3",
        'round(2.0 / 3, 6, "floor")',
        "round(2.0 / 3, 2)",
        'round(-2.5, 0, "half_even")',
        "Decimal(7)",
        "round(price * (2.0 / 3), 2)",
        "1.0 / 2 + 2.0 / 7",
        "round(1.0 / 3 + 2.0 / 7, 12)",
    )
    # Without a value beside them two quotients are one fraction too: 13 / 21.
    fractions = ["0.785714285714", "0.619047619048"]
    numbers = ["0.666666666667", "0.666666", "0.67"]
    assert _values(tmp_path, "postgres", *expressions) == [
        *numbers,
        "-CAST(2 AS pg_catalog.numeric(1, 0))",
        "CAST(7 AS pg_catalog.numeric(1, 0))",
        'CAST(round(div(((2.0 * "price") * 1000), CAST(3 AS pg_catalog.numeric)) '
        "* 0.001, 2) AS pg_catalog.numeric(14, 2))",
        *fractions,
    ]
    assert _values(tmp_path, "mysql", *expressions) == [
        *numbers,
        "-CAST(2 AS DECIMAL(1, 0))",
        "CAST(7 AS DECIMAL(1, 0))",
        "CAST(ROUND(((2.0 * `price`) + 0.000) / CAST(3 AS DECIMAL(19, 0)), 2) "
        "AS DECIMAL(14, 2))",
        *fractions,
    ]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_round_reads_the_exact_value_of_a_named_constant_quotient(
    tmp_path: Path, target: str
) -> None:
    lets = "    let k = 2.0 / 3\n    let doubled = k * 2\n"
    body = "query q:\n    from orders\n{}    select a = {}, b = {}, c = {}\n"
    named = body.format(
        lets, "round(k * price, 2)", "round(doubled * price, 2)", 'round(k, 6, "floor")'
    )
    written = body.format(
        "", "round(2.0 / 3 * price, 2)", "round(4.0 / 3 * price, 2)", "0.666666"
    )
    results = [_emit(tmp_path, target, text).json for text in (named, written)]
    assert [result["diagnostics"] for result in results] == [[], []]
    assert results[0]["artifacts"] == results[1]["artifacts"]

    named = named.replace("from orders", "from t")
    sql = _project(tmp_path / "project", target, named)["sql"]
    outputs = sql.rpartition("SELECT")[2]
    assert "0.666666666667" not in outputs and "1.333333333333" not in outputs
    assert "CAST(0.666666 AS" in outputs


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_call_reads_a_named_constant_as_its_number(
    tmp_path: Path, target: str
) -> None:
    number = "1.0 / 1221 + 1.0 / 2948 + 1.0 / 595"
    items = ("abs({k})", "abs(-{k}) + 1", "coalesce(abs({k}), 1)", "nullif({k}, 1)")
    body = "query q:\n    from orders\n{let}    select:\n        whole = abs({n})\n"
    body += "".join(
        f"        v{at} = round({item} * price, 3)\n" for at, item in enumerate(items)
    )
    results = [
        _emit(tmp_path, target, body.format(**reads)).json
        for reads in (
            {"let": f"    let k = {number}\n    let n = -9\n", "k": "k", "n": "n"},
            {"let": "", "k": f"({number})", "n": "-9"},
        )
    ]
    codes = [[item["code"] for item in result["diagnostics"]] for result in results]
    assert codes == [["PIE-S2115"] * 4] * 2
    assert results[0]["artifacts"] == results[1]["artifacts"]


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_name_of_an_int_that_no_int_holds_is_computed_in_sql(
    tmp_path: Path, target: str
) -> None:
    """The servers fail there, as where the calculation stands; one that comes back is a number."""
    number = "9223372036854775807 + 1"
    body = "query q:\n    from orders\n{let}    select:\n"
    for at, item in enumerate(
        (
            "abs({k})",
            "coalesce({k}, 1)",
            "{k} + 1",
            "1 if 5 < {k} else 0",
            "abs({k} - 1)",
        )
    ):
        body += f"        v{at} = {item}\n"
    texts = [
        _emit(tmp_path, target, body.format(**reads)).json["artifacts"][0]["sql"]
        for reads in (
            {"let": f"    let k = {number}\n", "k": "k"},
            {"let": "", "k": f"({number})"},
        )
    ]
    assert texts[0] == texts[1]
    assert texts[0].count(number) == 4
    assert "9223372036854775808" not in texts[0]


def _annuity(years: int) -> str:
    """The present value of yearly payments of 1.0 at 5 percent."""
    return " + ".join("1.0" + " / 1.05" * year for year in range(1, years + 1))


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb"])
def test_round_divides_by_several_constant_quotients_as_one_fraction(
    tmp_path: Path, target: str
) -> None:
    """1/1.05 is 20/21, so the fraction has a power of 21 below the line."""

    def rounded(name: str, value: str) -> str:
        text = f"query q:\n    from t\n    select a = round(price * ({value}), 2)\n"
        return str(_project(tmp_path / name, target, text)["sql"])

    for years in (3, 5, 8):
        whole = sum(20**k * 21 ** (years - k) for k in range(1, years + 1))
        quotient = rounded(f"quotient{years}", f"{whole}.0 / {21**years}")
        assert rounded(f"annuity{years}", _annuity(years)) == quotient
    minutes = rounded("minutes", "10800 / 3.141592653589793")
    assert rounded("degrees", "180 / 3.141592653589793 * 60") == minutes
    assert rounded("radians", "60 / (3.141592653589793 / 180)") == minutes


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb"])
@pytest.mark.parametrize(
    ("constant", "factor", "number"),
    [
        ("1.0" + " / 1.05" * 15, "0.481017098091", "0.481017098091"),
        (
            "(1.0 / 1.05)" + " * (1.0 / 1.05)" * 14,
            "0.481017098090970",
            "0.481017098090970",
        ),
        (
            "180 / 3.141592653589793",
            "180.0 / 3.141592653589793",
            "57.295779513082325",
        ),
    ],
)
def test_each_target_has_room_beside_a_long_constant(
    tmp_path: Path, target: str, constant: str, factor: str, number: str
) -> None:
    """The type of 180 / 3.141592653589793 counts 18 digits before the point, and MySQL has no
    words for a sum times that: the quotient divides the product, and is a number elsewhere."""
    body = "query q:\n    from {}\n    group by id\n    select id, a = round({}, 2)\n"
    fields = (("id", "Int", False), ("price", "Decimal(12, 2)", False))
    values = {
        "sum(price)": factor,
        "sum(price * id)": factor,
        "avg(price)": number,
        "sum(price) / count()": number,
        # A short constant beside it keeps its divisor, so that a tie rounds up.
        "id * (1.0 / 1.2) + max(price)": number,
    }
    for index, (value, same) in enumerate(values.items()):
        texts = [f"{value} * ({constant})", f"{value} * {same}"]
        sql = [
            _project(tmp_path / f"{index}{k}", target, body.format("t", text), fields)
            for k, text in enumerate(texts)
        ]
        assert sql[0]["sql"] == sql[1]["sql"]
        if target != "duckdb":
            run = _emit(tmp_path, target, body.format("orders", texts[0]))
            assert (run.code, run.err) == (0, b""), run.out
            codes = [item["code"] for item in run.json["diagnostics"]]
            assert codes == ["PIE-S2115"] * (" / " not in same)


@pytest.mark.parametrize("target", ["postgres", "mysql", "duckdb"])
def test_a_round_reads_a_fraction_too_long_to_divide_rounded_once(
    tmp_path: Path, target: str
) -> None:
    """At 26 terms the fraction passes 260 digits and is one number of 130, which ends in an even
    digit. Each term of the sum is rounded at 12 places, and the sum of the exact terms once."""
    rate, exact = Fraction("1.0035416667"), Fraction()
    for years in range(1, 27):
        exact += 1 / rate**years
        terms = _annuity(years).replace("1.05", "1.0035416667")
        if years in (13, 26):
            text = f"query q:\n    from t\n    select a = round(price * ({terms}), 2)\n"
            sql = str(_project(tmp_path / f"{years}", target, text)["sql"])
            number = Decimal(int(exact * 10**12 + Fraction(1, 2))).scaleb(-12)
            assert str(number) in sql


def test_a_constant_quotient_beside_a_float_is_the_nearest_binary64(
    tmp_path: Path,
) -> None:
    expressions = {
        "(score - 32) * (5.0 / 9)": 180.0 * (5.0 / 9.0),
        "score * (1.0 / 3 + 1)": 212.0 * (4.0 / 3.0),
        "score + 0.1 / 0.3": 212.0 + 1.0 / 3.0,
        "score * third": 212.0 * (1.0 / 3.0),
        "Float(-(1.0 / 3))": -1.0 / 3.0,
        **{
            f"score * ({_annuity(years)})": 212.0
            * float(sum(Fraction(20, 21) ** year for year in range(1, years + 1)))
            for years in (5, 8)
        },
        # 72 decimal places, more digits than a Decimal has.
        "score * (r * r * r * r * r * r)": 212.0 * float(Fraction(20, 21) ** 6),
    }
    items = "".join(f"        v{k} = {text}\n" for k, text in enumerate(expressions))
    source = (
        "shape Order:\n    score: Float\n\nsource orders: Order = {}.table({!r})\n\n"
        "query q:\n    from orders\n    let third = 1.0 / 3\n    let r = 1.0 / 1.05\n"
        "    select:\n" + items
    )
    for target, quotient in (
        ("postgres", "* CAST('0.5555555555555556' AS pg_catalog.float8)"),
        ("mysql", "* 0.5555555555555556e0"),
        ("sqlite", "* 0.5555555555555556"),
    ):
        run = cli_public.emit_sql(
            tmp_path, source.format(target, "orders").replace("'", '"'), target
        )
        assert (run.code, run.err) == (0, b"")
        assert quotient in run.out.decode()
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE orders (score REAL)")
        database.execute("INSERT INTO orders VALUES (212.0)")
        (row,) = database.execute(run.out.decode()).fetchall()
    assert dict(zip(expressions, row, strict=True)) == expressions


@pytest.mark.parametrize("name", ["lag", "lead"])
def test_a_window_default_is_a_field_or_one_number_constant(
    tmp_path: Path, name: str
) -> None:
    """A number takes the type of the value, a `Decimal(...)` keeps its own, and the result
    holds both."""
    window = "window(order by id)"
    defaults = {
        "0": ("CAST(0 AS pg_catalog.numeric(1, 0))", "12, 2"),
        "0.5": ("0.5", "12, 2"),
        "0.125": ("0.125", "13, 3"),
        "0.5 - 1": ("-0.5", "12, 2"),
        "1 + 1": ("CAST(2 AS pg_catalog.numeric(1, 0))", "12, 2"),
        'Decimal("0.5")': ("0.5", "12, 2"),
        "k": ("0.5", "16, 2"),
        "-k": ("-0.5", "16, 2"),
    }
    floats = {
        "-(1.0 / 3)": "-0.3333333333333333",
        "-half": "-0.5",
        "-Float(0.5)": "-0.5",
        "Float(1)": "1.0",
        "-Float(2)": "-2.0",
    }
    source = (
        "shape Order:\n    id: Int\n    price: Decimal(12, 2)\n    score: Float\n"
        "    key = unique(id)\n\nk: Decimal(15, 1) = 0.5\nhalf: Float = 0.5\n\n"
        'source orders: Order = postgres.table("orders")\n\n'
        "query q:\n    from orders\n    select:\n        id\n"
        f"        v = {name}({{}}, 1, {{}}) {window}\n"
    )

    def emitted(value: str, default: str) -> dict[str, Any]:
        return cli_public.emit_sql(
            tmp_path, source.format(value, default), "postgres", "--format", "json"
        ).json

    for default, (text, digits) in defaults.items():
        found = emitted("price", default)
        assert found["diagnostics"] == [], default
        assert (
            f'CAST({name.upper()}("price", 1, {text}) OVER (ORDER BY "id" ASC) '
            f"AS pg_catalog.numeric({digits}))"
        ) in found["artifacts"][0]["sql"], default
    for default, text in floats.items():
        assert (
            f"{name.upper()}(\"score\", 1, CAST('{text}' AS pg_catalog.float8))"
        ) in emitted("score", default)["artifacts"][0]["sql"], default
    # A Decimal turns into no Float, and a Float number into no Decimal.
    for value, default in (("score", "k"), ("price", "Float(0.5)")):
        (diagnostic,) = emitted(value, default)["diagnostics"]
        assert diagnostic["code"] == "PIE-S2104"
        assert "the same exact type" in diagnostic["message"]
    # Only a sign stands before a number.
    for default in ("not k", 'not Decimal("0.5")', "-(not k)", "not 1"):
        codes = {item["code"] for item in emitted("price", default)["diagnostics"]}
        assert "PIE-S2104" in codes, default


@pytest.mark.parametrize("target", ["postgres", "mysql"])
def test_a_group_key_that_converts_a_decimal_constant_is_no_bare_number(
    tmp_path: Path, target: str
) -> None:
    """PostgreSQL refuses `GROUP BY 0.5`: a non-integer constant."""
    for key, written in (
        ("Decimal(k)", "0.5"),
        ("-Decimal(k)", "-0.5"),
        ("Decimal(Decimal(0.5, 3, 2), 3, 2)", "0.50"),
    ):
        run = cli_public.emit_sql(
            tmp_path,
            "shape Order:\n    id: Int\n\nk: Decimal(3, 1) = 0.5\n\n"
            f'source orders: Order = {target}.table("orders")\n\n'
            f"query q:\n    from orders\n    let part = {key}\n    group by part\n"
            "    select n = count(), part\n",
            target,
        )
        assert (run.code, run.err) == (0, b"")
        sql = " ".join(run.out.decode().split())
        assert f"GROUP BY COALESCE({written}, {written})" in sql, key


def test_a_let_constant_is_its_literal_where_an_operator_reads_it(
    tmp_path: Path,
) -> None:
    expected = {
        "postgres": (
            "\"score\" * CAST('1.05' AS pg_catalog.float8)",
            'CAST("price" * 0.05 AS pg_catalog.numeric(14, 4))',
            "0.05",
            "COALESCE(\"score\", (-CAST('0.0' AS pg_catalog.float8)))",
            'CAST(round("price", 1) AS pg_catalog.numeric(12, 1))',
        ),
        "mysql": (
            "`score` * 1.05e0",
            "CAST(`price` * 0.05 AS DECIMAL(14, 4))",
            "0.05",
            "COALESCE(`score`, (-0.0e0))",
            "CAST(ROUND(`price`, 1) AS DECIMAL(12, 1))",
        ),
    }
    for target, values in expected.items():
        run = cli_public.emit_sql(
            tmp_path,
            "shape Order:\n    price: Decimal(12, 2)\n    score: Float | None\n"
            f'source orders: Order = {target}.table("orders")\n'
            "table result:\n    from orders\n"
            "    let k = 0.05\n    let z = -0.0\n    let places = 1\n"
            "    select:\n        a = score * (1 + k)\n        b = price * k\n"
            "        c = k\n        d = coalesce(score, z)\n"
            "        e = round(price, places)\n",
            target,
            "--format",
            "json",
        )
        assert (run.code, run.err) == (0, b""), run.out
        sql = run.json["artifacts"][0]["sql"]
        quote = '"' if target == "postgres" else "`"
        for name, value in zip("abcde", values, strict=True):
            assert f"    {value} AS {quote}{name}{quote}" in sql


def test_a_let_constant_is_the_fraction_of_a_quantile(tmp_path: Path) -> None:
    source = (
        "shape Order:\n    id: Int\n    score: Float\n"
        'source orders: Order = postgres.table("orders")\n'
        "table result:\n    from orders\n    let q = 0.5 + 0.4\n    group by id\n"
        "    select:\n        id\n        a = quantile(score, FRACTION)\n"
    )
    sql = [
        cli_public.emit_sql(
            tmp_path, source.replace("FRACTION", fraction), "postgres"
        ).out
        for fraction in ("q", "0.9")
    ]
    assert b"PERCENTILE_CONT(CAST('0.9' AS pg_catalog.float8))" in sql[0]
    assert sql[0] == sql[1]


@pytest.mark.parametrize("project", (False, True))
@pytest.mark.parametrize("inline", (False, True))
def test_mysql_writes_each_rounded_step_once(
    tmp_path: Path, project: bool, inline: bool
) -> None:
    """MySQL fails for a value past its type without reading the value twice: SQL that
    did so was twice as long for each step, 2 MB for the twelfth."""
    steps = 12
    money, rate = ("amount", "tax") if project else ("price", "rate")
    if inline:
        value = money
        for _ in range(steps):
            value = f"round({value} * {rate}, 2)"
        lets = ""
    else:
        lets = "".join(
            f"    let r{n} = round({f'r{n - 1}' if n else money} * {rate}, 2)\n"
            for n in range(steps)
        )
        value = f"r{steps - 1}"
    body = f"query q:\n    from {'t' if project else 'orders'}\n{lets}    select id, v = {value}\n"
    if project:
        sql = _project(tmp_path / "p", "mysql", body)["sql"]
    else:
        run = _emit(tmp_path, "mysql", body)
        assert (run.code, run.err) == (0, b""), run.out
        sql = run.json["artifacts"][0]["sql"]
    assert sql.count("ROUND(") == steps
    assert sql.count("JSON_VALUE(") > steps / 2
    assert len(sql) < 10_000, len(sql)


def test_a_mysql_project_reads_both_sides_of_an_equality_in_one_type(
    tmp_path: Path,
) -> None:
    """A MySQL hash join compares two Decimals in DECIMAL(most digits, most places), whose
    largest value stands for a larger one, and warns. Bounds and literals need no conversion."""
    items = (
        "n == amount",
        "amount != n",
        "n in (amount)",
        "same_value(amount, n)",
        "n < amount",
        "amount == 5",
        "n in (amount, 5)",
        # Decimal(15, 2) holds a Decimal(12, 2).
        "amount == price",
        # MySQL reads two equal bounds as an equality.
        "amount <= n <= price",
    )
    body = "query q:\n    from t\n    select:\n" + "".join(
        f"        v{n} = {text}\n" for n, text in enumerate(items)
    )
    document = _project(tmp_path / "p", "mysql", body)
    sql = document["sql"]
    # `same_value` writes each side twice.
    assert sql.count(" AS DECIMAL(21,2))") == sql.count(" AS DECIMAL(") == 6, sql
    data = json.dumps(document, ensure_ascii=False)
    assert emission_public.decode_public(data.encode()) == document
    for after in ("AS DECIMAL(20,2)", "AS SIGNED)"):
        with pytest.raises(ValueError):
            emission_public.decode_public(
                data.replace("AS DECIMAL(21,2)", after).encode()
            )
    assert "numeric(" not in _project(tmp_path / "pg", "postgres", body)["sql"]


def test_a_mysql_project_reads_a_key_of_as_many_bytes_in_the_wider_type(
    tmp_path: Path,
) -> None:
    """With batched key access MySQL gives a value past a DECIMAL index its largest one where
    both types have as many bytes before the decimal point, as 10 and 11 digits do."""
    body = "query q:\n    from t\n    where amount == amount + 1\n    select id\n"
    document = _project(tmp_path / "p", "mysql", body)
    assert "(CAST(`s0`.`amount` AS DECIMAL(13,2)) = " in document["sql"]
    data = json.dumps(document, ensure_ascii=False).encode()
    assert emission_public.decode_public(data) == document


def test_a_mysql_file_bounds_an_equality_that_a_key_may_round(tmp_path: Path) -> None:
    """In a single file two bounds beside `=` keep an index on either side and need no digits."""
    tests = {
        "amount == price": "`amount` = `price` AND `amount` <= `price` AND `amount` >= `price`",
        "price != amount": "`price` < `amount` OR `price` > `amount`",
        "amount in (price)": "`amount` IN (`price`) AND `amount` <= `price` AND `amount` >= `price`",
        "same_value(price, amount)": "(`price` <=> `amount` AND "
        "COALESCE(`price` <= `amount` AND `price` >= `amount`, TRUE))",
        "price <= amount <= price": "`amount` BETWEEN `price` AND `price` AND "
        "`amount` <= `price` AND `amount` >= `price`",
        "price <= amount <= wide": "`amount` BETWEEN `price` AND `wide`",
        "huge == fine": "`huge` = `fine` AND `huge` <= `fine` AND `huge` >= `fine`",
        "amount < price": "`amount` < `price`",
        "price == 5": "`price` = 5",
        "amount in (price, 5)": "`amount` IN (`price`, 5)",
        # Decimal(38, 10) holds a Decimal(15, 2).
        "price == wide": "`price` = `wide`",
    }
    body = "query q:\n    from orders\n    select:\n" + "".join(
        f"        v{n} = {text}\n" for n, text in enumerate(tests)
    )
    run = _emit(tmp_path, "mysql", body)
    assert (run.code, run.err) == (0, b""), run.out
    lines = run.json["artifacts"][0]["sql"].splitlines()
    for n, test in enumerate(tests.values()):
        assert f"    {test} AS `v{n}`" in [line.rstrip(",") for line in lines], lines


_WRITTEN = re.compile(r"`whole` = (.+) AND `whole` <= (.+) AND `whole` >= (.+)")


@pytest.mark.parametrize(
    ("side", "bounded"),
    [
        ("coalesce(price, bound)", True),
        ("coalesce(price, k)", True),
        ("coalesce(price, 2 + 3)", True),
        ("coalesce(price, abs(5))", True),
        ("coalesce(price, (5 if paid else 6))", True),
        ("max(price, bound)", True),
        ("price if paid else bound", True),
        ("nullif(coalesce(price, bound), amount)", True),
        ("coalesce(-coalesce(price, bound), price)", True),
        # Decimal(14, 2) holds a Decimal(12, 1), and each of these has that type in MySQL too.
        ("room", False),
        ("-abs(room)", False),
        ("nullif(room, price)", False),
        ("coalesce(room, room)", False),
        ("wide * price", False),
    ],
)
def test_a_mysql_file_knows_the_digits_of_a_side_that_has_them_in_mysql(
    side: str, bounded: bool, tmp_path: Path
) -> None:
    """MySQL gives COALESCE(price, 5) the two digits more of a DECIMAL(12, 2) and not the 19 of an
    Int, so its hash join took a stored 9999999999.99 for a `whole` of 25000000000."""
    source = (
        FIELDS.replace(
            "    paid: Bool\n", "    paid: Bool\n    room: Decimal(14, 2)\n"
        ).replace("whole: Decimal(12, 0)", "whole: Decimal(12, 1)")
        + 'source orders: Order = mysql.table("orders")\n\nbound: Int = 5\n\n'
        + f"query q:\n    from orders\n    let k = 5\n    where whole == ({side})\n    select id\n"
    )
    run = cli_public.emit_sql(tmp_path, source, "mysql", "--format", "json")
    assert (run.code, run.err) == (0, b""), run.out
    test = run.json["artifacts"][0]["sql"].partition("\nWHERE ")[2]
    written = _WRITTEN.fullmatch(test)
    assert (written is not None and len(set(written.groups())) == 1) == bounded, test
    assert bounded or " AND " not in test, test


def test_a_mysql_file_bounds_only_a_test_that_a_key_may_answer(tmp_path: Path) -> None:
    """MySQL looks for a key under AND, OR and NOT alone, and in each EXISTS again."""
    plain = "`price` = `amount`"
    bounds = f"{plain} AND `price` <= `amount` AND `price` >= `amount`"
    tests = {
        "not (price == amount)": f"NOT ({bounds})",
        "paid and price == amount": f"`paid` AND ({bounds})",
        "(1 if price == amount else 0) == 1": f"(CASE WHEN ({plain}) THEN 1 ELSE 0 END) = 1",
        "coalesce(price == amount, False)": f"COALESCE(({plain}), FALSE)",
        "(price == amount) == paid": f"({plain}) = `paid`",
        "any(o.amount == orders.price for o in orders) if paid else paid": "CASE WHEN `paid` THEN"
        " EXISTS (SELECT 1 FROM `orders` AS `_pietto_value_1` WHERE"
        " `_pietto_value_1`.`amount` = `orders`.`price`"
        " AND `_pietto_value_1`.`amount` <= `orders`.`price`"
        " AND `_pietto_value_1`.`amount` >= `orders`.`price`) ELSE `paid` END",
    }
    body = "query q:\n    from orders\n    select:\n" + "".join(
        f"        v{n} = {text}\n" for n, text in enumerate(tests)
    )
    run = _emit(tmp_path, "mysql", body)
    assert (run.code, run.err) == (0, b""), run.out
    lines = [line.rstrip(",") for line in run.json["artifacts"][0]["sql"].splitlines()]
    for n, test in enumerate(tests.values()):
        assert f"    {test} AS `v{n}`" in lines, lines


@pytest.mark.parametrize(
    "test", ["{} == wide", "{} != amount", "{} in (rate,)", "same_value({}, amount)"]
)
def test_a_mysql_file_reads_each_staged_condition_once(
    test: str, tmp_path: Path
) -> None:
    """The bounds would write the step before three times: 236 kB for the eighth step."""
    sizes = []
    for steps in (4, 8, 12):
        lets = "".join(
            f"    let y{n} = whole if {test.format(f'y{n - 1}')} else price\n"
            for n in range(1, steps + 1)
        )
        run = _emit(
            tmp_path,
            "mysql",
            f"query q:\n    from orders\n    let y0 = fine\n{lets}    where y{steps} == amount\n"
            "    select id\n",
        )
        assert (run.code, run.err) == (0, b""), run.out
        sizes.append(len(run.json["artifacts"][0]["sql"]))
    assert sizes[2] - sizes[1] == sizes[1] - sizes[0], sizes


@pytest.mark.parametrize(
    ("target", "image", "expected"),
    (
        (
            "postgres",
            '(CAST("price" AS double precision))',
            {
                "sum(Float(price))": "SUM({} + 0.0)",
                "avg(Float(price))": "SUM({} + 0.0) / COUNT({})",
                "stddev(Float(price))": "SQRT(CAST(VAR_SAMP({}) AS double precision))",
                "Float(sum(price)) / count(price)": '(CAST(COALESCE(SUM("price"), 0) AS double'
                ' precision)) / COUNT("price")',
            },
        ),
        (
            "mysql",
            "(CAST(`price` AS DOUBLE))",
            {
                "sum(Float(price))": "THEN SUM({}) + 0e0 ELSE",
                "avg(Float(price))": "THEN SUM({}) + 0e0 ELSE SUM({} * 0.5e0) * 2e0 END"
                " / COUNT({})",
                "stddev(Float(price))": "STDDEV_SAMP({})",
                "Float(sum(price)) / count(price)": "(CAST(COALESCE(SUM(`price`), 0) AS DOUBLE))"
                " / COUNT(`price`)",
            },
        ),
    ),
)
def test_a_float_conversion_is_written_in_and_around_an_aggregate(
    tmp_path: Path, target: str, image: str, expected: dict[str, str]
) -> None:
    head = (
        "shape Line:\n    price: Decimal(12, 2)\n"
        f'source lines: Line = {target}.table("lines")\n'
    )
    for call, text in expected.items():
        run = cli_public.emit_sql(
            tmp_path,
            f"{head}query q:\n    from lines\n    select x = {call}\n",
            target,
            "--format",
            "json",
        )
        assert run.code == 0, run.json
        assert text.replace("{}", image) in run.json["artifacts"][0]["sql"], call
    # A `let` that names the conversion is its value.
    named, direct = (
        cli_public.emit_sql(
            tmp_path,
            f"{head}query q:\n    from lines\n    let w = Float(price)\n"
            f"    select x = avg({argument} * 2.0)\n",
            target,
        )
        for argument in ("w", "Float(price)")
    )
    assert named.code == 0 and named.out == direct.out
