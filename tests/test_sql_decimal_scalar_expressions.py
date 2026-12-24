import json
import re
from dataclasses import replace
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


FIELDS = """shape Order:
    id: Int
    price: Decimal(12, 2)
    rate: Decimal(15, 2)
    wide: Decimal(38, 10)
    fine: Decimal(30, 20)
    huge: Decimal(50, 0)
    tiny: Decimal(18, 16)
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
    }
    checked = {"rate * (1 - rate) * (1 + rate)"}
    name = r"pg_catalog\.numeric" if target == "postgres" else "DECIMAL"
    for expression, digits in types.items():
        run = _emit(
            tmp_path,
            target,
            f"query q:\n    from orders\n    select id, v = {expression}\n",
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


def test_a_decimal_total_is_converted_and_mysql_tests_one_past_its_type(
    tmp_path: Path,
) -> None:
    body = "query q:\n    from orders\n    select t = sum(price), w = sum(wide)\n"
    sql = [
        _emit(tmp_path, target, body).json["artifacts"][0]["sql"].split("\n")
        for target in ("postgres", "mysql")
    ]
    assert 'CAST(SUM("price") AS pg_catalog.numeric(31, 2)) AS "t"' in sql[0][1]
    assert 'CAST(SUM("wide") AS pg_catalog.numeric(38, 10)) AS "w"' in sql[0][2]
    assert "CAST(SUM(`price`) AS DECIMAL(31, 2)) AS `t`" in sql[1][1]
    assert (
        "JSON_VALUE(CAST(SUM(`wide`) AS JSON), '$' "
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
        end = f"AS JSON), '$' RETURNING DECIMAL({digits}) ERROR ON ERROR)"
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
        assert ("AVG(JSON_VALUE(" in run.json["artifacts"][-1]["sql"]) == tested
    # MySQL's hash of an equality clamps to the wider of two types, and `x` passes its own.
    for value, bounds in (("x", True), ("price", False)):
        query = f"query q:\n    from orders\n    where any(o.{value} == orders.price for o in a)\n    select id\n"
        run = _emit(tmp_path, "mysql", body + query)
        assert run.code == 0, run.out
        assert (" <= " in run.json["artifacts"][-1]["sql"]) == bounds, run.out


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
    tested = "AS JSON), '$' RETURNING DECIMAL(31, 2) ERROR ON ERROR)"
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
        "JSON_VALUE(CAST(`price` * (`total` * `total`) AS JSON), '$' "
        "RETURNING DECIMAL(31, 2) ERROR ON ERROR) > 3"
    ) in sql["lost"]
    # A product of two BIGINTs has at most 19 digits, so its SUM stays within 65.
    assert "SUM((`price` * (`amount` * `amount`)))" in sql["added"]
    # A row that the table leaves out fails nothing, though MySQL may test the value first: a
    # guard stands around the test, not in it.
    tested = "AS JSON), '$' RETURNING DECIMAL(31, 2) ERROR ON ERROR)"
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
        "at most 38: round an operand first, round(x, n)"
    )
    for target in ("postgres", "mysql"):
        assert refused(target, "fine * fine") == [("PIE-S2116", past)]
        run = _emit(
            tmp_path, target, "query q:\n    from orders\n    select v = fine * fine\n"
        )
        (diagnostic,) = run.json["diagnostics"]
        assert diagnostic["suggestion"] == "round an operand first, round(x, n)"
        assert refused(target, "round(fine, 10) * fine") == []
    for expression, reason in (
        ("tiny * tiny", "MySQL holds at most 30 decimal places"),
        ("wide * wide * wide", "nine words of nine digits"),
        # MySQL keeps the whole words of a value that it computed.
        ("huge - huge + round(fine, 28)", "nine words of nine digits"),
    ):
        assert refused("postgres", expression) == []
        ((code, message),) = refused("mysql", expression)
        assert code == "PIE-B1000" and reason in message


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


def _project(root: Path, target: str, body: str) -> dict[str, Any]:
    from pietto.compiler import compile_sql

    money = [
        (name, "Decimal(15, 2)", name == "tax") for name in ("price", "rate", "tax")
    ]
    case = replace(
        forms.generate(0, "narrow"),
        fields=(
            ("id", "Int", False),
            *money,
            ("amount", "Decimal(12, 2)", False),
            ("n", "Int", True),
            ("paid", "Bool", False),
        ),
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
    assert emission.status == "VERIFIED", document["blockers"]
    return document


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
        # Decimal(14, 2) holds a Decimal(12, 0), and each of these has that type in MySQL too.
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
        FIELDS.replace("    paid: Bool\n", "    paid: Bool\n    room: Decimal(14, 2)\n")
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
