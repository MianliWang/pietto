from __future__ import annotations

import json
import re
import sqlite3
from contextlib import closing
from itertools import count
from pathlib import Path
from typing import Any

import _pietto_sql_sqlite as sqlite
import pytest

import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
SOURCE = REPO_ROOT / "tests/fixtures/sqlite/single_file.pietto"
SQL_GOLDEN = REPO_ROOT / "tests/fixtures/golden/emit_sqlite_single_file.sql"
JSON_GOLDEN = REPO_ROOT / "tests/fixtures/golden/emit_sqlite_single_file.json"
HEADER = """shape User:
    id: Int
    name: Text
    active: Bool
    score: Float | None
    amount: Decimal(10, 2)
    born: Date
    seen: Timestamp
    uid: UUID

shape Order:
    id: Int
    user_id: Int

source users: User = sqlite.table("users")
source orders: Order = sqlite.table("orders")
source others: User = postgres.table("others")

"""


def test_text_cli_matches_the_reviewed_golden(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    assert cli.main(["emit-sql", str(SOURCE), "--dialect", "sqlite"]) == 0
    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.encode("utf-8") == SQL_GOLDEN.read_bytes()

    output = tmp_path / "out.sql"
    arguments = ["emit-sql", str(SOURCE), "--dialect", "sqlite", "--output"]
    assert cli.main([*arguments, str(output)]) == 0
    assert capsys.readouterr() == ("", "")
    assert output.read_bytes() == SQL_GOLDEN.read_bytes()


def test_json_cli_matches_the_structural_v1_golden(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.chdir(REPO_ROOT)
    path = SOURCE.relative_to(REPO_ROOT).as_posix()

    assert cli.main(["emit-sql", path, "--dialect", "sqlite", "--format=json"]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    document = json.loads(captured.out)
    golden = json.loads(JSON_GOLDEN.read_text(encoding="utf-8"))
    # The CLI spells the input path as the platform does.
    assert document == {**golden, "path": str(Path(golden["path"]))}
    assert (document["schema_version"], document["dialect"]) == (1, "sqlite")


def test_refusals_keep_backend_order_and_the_other_artifacts(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "mixed.pietto"
    path.write_text(
        HEADER
        + "query first_ok:\n    from users\n    select:\n        id\n\n"
        + "query bad:\n    from users\n    select:\n        x = now()\n\n"
        + "table second_ok:\n    from users\n    where active\n"
        + "    select:\n        name\n    limit 0\n\n"
        + "query worse:\n    from users\n    select:\n        amount\n",
        encoding="utf-8",
    )

    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert captured.out == (
        "-- first_ok\nSELECT\n    `users`.`id` AS `id`\nFROM `users`;\n\n"
        "-- second_ok\nSELECT\n    `users`.`name` AS `name`\nFROM `users`\n"
        "WHERE `users`.`active`\nLIMIT 0;\n"
    )
    assert [
        line.split(" error: ", maxsplit=1)[1].split(". ", maxsplit=1)[0]
        for line in captured.err.splitlines()
    ] == [
        "SQLite SQL emission is not implemented for RelationIR: bad",
        "SQLite SQL emission is not implemented for RelationIR: worse",
    ]

    assert (
        cli.main(["emit-sql", str(path), "--dialect", "sqlite", "--format=json"]) == 1
    )
    document = json.loads(capsys.readouterr().out)
    assert document["ok"] is False and document["dialect"] == "sqlite"
    assert [item["name"] for item in document["artifacts"]] == ["first_ok", "second_ok"]
    assert [item["code"] for item in document["diagnostics"]] == ["PIE-B1000"] * 2


@pytest.mark.parametrize("output", ["text", "json"])
def test_a_file_with_a_top_level_constant_refuses_every_relation(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], output: str
) -> None:
    """D78.01: the IR holds a constant read as its literal, so SQLite refuses
    every relation of a file that declares a constant, with `--set` or not,
    naming the first constant in source order."""

    path = tmp_path / "constant.pietto"
    path.write_text(
        HEADER
        + "cutoff: Int = 5\n\nbase: Int = 1\n\n"
        + "query reads:\n    from users\n    where id > cutoff\n"
        + "    select:\n        id\n\n"
        + "query other:\n    from users\n    select:\n        name\n",
        encoding="utf-8",
    )
    reason = (
        "SQLite single-file SQL reads no top-level constant yet, and this file "
        "declares constant cutoff"
    )
    for settings in ((), ("--set", "cutoff=7")):
        arguments = ["emit-sql", str(path), "--dialect", "sqlite", *settings]
        assert cli.main([*arguments, f"--format={output}"]) == 1
        captured = capsys.readouterr()
        if output == "json":
            document = json.loads(captured.out)
            assert document["artifacts"] == []
            messages = [item["message"] for item in document["diagnostics"]]
        else:
            assert captured.out == ""
            messages = [
                line.split(" error: ", maxsplit=1)[1]
                for line in captured.err.splitlines()
            ]
        assert messages == [
            f"SQLite SQL emission is not implemented for RelationIR: {name}. {reason}"
            for name in ("reads", "other")
        ]


def test_names_are_backtick_quoted_and_literals_unsigned(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A backtick in a name is doubled, a non-ASCII name kept, and each
    literal written unsigned: Bool as 1 or 0, the Int maximum in full, a
    Float in its shortest form and Text with its quote doubled."""

    path = tmp_path / "names.pietto"
    path.write_text(
        "shape T:\n    id: Int\n\n"
        'source t: T = sqlite.table("odd`name \u00e9")\n\n'
        "query q:\n    from t\n    select:\n        id\n"
        "        yes = True\n        no = False\n        zero = 0\n"
        "        top = 9223372036854775807\n"
        "        nought = Float(0.0)\n        tenth = Float(0.1)\n"
        "        big = Float(1000000000000000000000000000000.0)\n"
        '        text = "it\'s `x`\\n"\n',
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
    assert capsys.readouterr() == (
        "-- q\nSELECT\n"
        "    `odd``name \u00e9`.`id` AS `id`,\n"
        "    1 AS `yes`,\n    0 AS `no`,\n    0 AS `zero`,\n"
        "    9223372036854775807 AS `top`,\n"
        "    0.0 AS `nought`,\n    0.1 AS `tenth`,\n    1e+30 AS `big`,\n"
        "    'it''s `x`\n' AS `text`\n"
        "FROM `odd``name \u00e9`;\n",
        "",
    )


@pytest.mark.parametrize(
    "expression",
    [
        "sum(amount)",
        "sum(amount) if count(amount) > 0 else None",
        "sum(amount) window()",
        "sum(amount) window() if count(amount) window() > 0 else None",
    ],
)
def test_a_decimal_sum_needs_a_sqlite_storage_contract(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], expression: str
) -> None:
    path = tmp_path / "amounts.pietto"
    path.write_text(
        HEADER + f"query q:\n    from users\n    select s = {expression}\n",
        encoding="utf-8",
    )
    assert (
        cli.main(["emit-sql", str(path), "--dialect", "sqlite", "--format", "json"])
        == 1
    )
    result = json.loads(capsys.readouterr().out)
    assert not result["artifacts"]
    [error] = [d for d in result["diagnostics"] if d["severity"] == "error"]
    assert error["code"] == "PIE-B1000"
    assert error["message"].endswith(
        "SQLite single-file SQL cannot sum Decimal values without a storage contract. "
        "Use a SQLite project and declare how the Decimal column is stored"
    )


def test_distinct_and_nullable_membership_are_emitted_together(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "filters.pietto"
    path.write_text(
        HEADER + "query names:\n    from users\n"
        '    where 0 <= id <= 10 and name in ("a", "B")\n'
        "    select distinct label = name, active\n"
        "    order by label desc, active\n    limit 2\n"
        "query scores:\n    from users\n"
        "    where score not in (0.0, None)\n"
        "    select n = count_distinct(score)\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
    sql = capsys.readouterr().out
    assert "SELECT DISTINCT\n" in sql
    assert "`users`.`id` BETWEEN 0 AND 10" in sql
    assert "`users`.`name` IN ('a', 'B')" in sql
    assert "DESC NULLS LAST" in sql and "LIMIT 2" in sql
    assert "`users`.`score` NOT IN (0.0, NULL)" in sql
    assert "COUNT(DISTINCT `users`.`score`)" in sql


def test_an_in_list_does_not_coerce_an_int_value_to_float(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "mixed.pietto"
    path.write_text(
        HEADER
        + "query q:\n    from users\n    where score in (id, 2)\n    select id\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert "PIE-S2105" in captured.err and not captured.out


def test_an_int_literal_beside_a_float_is_the_nearest_float(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "literals.pietto"
    path.write_text(
        HEADER + "query q:\n    from users\n"
        "    where score in (1, 9007199254740993) or 0 <= score <= 10\n    select id\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 0
    sql = capsys.readouterr().out
    assert "`users`.`score` IN (1.0, 9007199254740992.0)" in sql
    assert "`users`.`score` BETWEEN 0.0 AND 10.0" in sql


_ITEMS = """shape Item:
    order_id: Int
    qty: Int
    f: Float
    g: Float | None
    seen: Timestamp
    order_id_key = unique(order_id)
shape Order:
    id: Int
    region: Text
    at: Timestamp
    day: Date
    order_key = unique(id)

source items: Item = sqlite.table("items")
source orders: Order = sqlite.table("orders")

"""
_OVERFLOW = "ABS(-9223372036854775807 - 1)"
_FINITE = "BETWEEN -1.7976931348623157e308 AND 1.7976931348623157e308"


def _emit(tmp_path: Path, capsys: Any, body: str) -> tuple[str, str]:
    """The SQL of the file's last relation, or the reason of its refusal."""
    path = tmp_path / "items.pietto"
    path.write_text(_ITEMS + body, encoding="utf-8")
    code = cli.main(["emit-sql", str(path), "--dialect", "sqlite", "--format=json"])
    document = json.loads(capsys.readouterr().out)
    assert code == (0 if document["ok"] else 1)
    if document["ok"]:
        return document["artifacts"][-1]["sql"], ""
    codes = {d["code"] for d in document["diagnostics"] if d["severity"] == "error"}
    assert codes == {"PIE-B1000"}, document
    return "", document["diagnostics"][-1]["message"].split(". ", maxsplit=1)[1]


@pytest.mark.parametrize(
    "key",
    [
        '"a" is None',
        '"a" is not None',
        "Float(0.5) is not None",
        "(-1) is not None",
        "True is not None",
        "(qty in ()) is not None",
        "qty == 1 and False",
        "False and qty == 1",
        "qty == 1 and order_id in ()",
        '(qty == 1 and "a" is None) is not None',
    ],
)
def test_a_key_that_the_parser_of_sqlite_makes_a_number_is_no_column(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], key: str
) -> None:
    """SQLite sorts and groups by the column of that number, or fails where there is none."""
    items = [(1, 7), (2, 8), (3, 9)]
    ordered = "    select qty, order_id\n"
    joined = "    let o = orders\n    left join o on o.id == items.order_id\n"
    for body, rows in [
        (f"{ordered}    order by {key}, order_id desc\n", [(9, 3), (8, 2), (7, 1)]),
        (
            f"{joined}    select items.qty, items.order_id\n"
            f"    order by {re.sub('(qty|order_id)', r'items.\1', key)}, items.order_id desc\n",
            [(9, 3), (8, 2), (7, 1)],
        ),
        (f"    let k = {key}\n    group by k\n    select n = count(), k\n", None),
    ]:
        sql, reason = _emit(tmp_path, capsys, f"query q:\n    from items\n{body}")
        assert not reason
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute("CREATE TABLE items (order_id INTEGER, qty INTEGER)")
            connection.execute("CREATE TABLE orders (id INTEGER)")
            connection.executemany("INSERT INTO items VALUES (?, ?)", items)
            found = connection.execute(sql).fetchall()
        assert found == rows if rows else [n for n, _ in found] == [3], sql


def test_chained_tests_of_a_file_prepare_in_little_memory(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite multiplies `(a and b) or (a and c)` out of a WHERE, gigabytes for this chain."""
    chain = "".join(
        f"query q{i}:\n    from q{i - 1}\n    select:\n        order_id\n        qty\n"
        f"        ok = (ok and order_id == {i}) or (ok and qty == {i})\n\n"
        for i in range(1, 8)
    )
    first = "query q0:\n    from items\n    select order_id, qty, ok = qty > 1\n\n"
    last = "query q:\n    from q7\n    where ok\n    select order_id\n"
    sql, reason = _emit(tmp_path, capsys, first + chain + last)
    assert not reason
    assert sqlite.rows_in_little_memory(sql, "items (order_id, qty)") == "[]\n"


def test_a_join_names_its_inputs_and_checks_sums_and_arithmetic(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    rows = """query q:
    from items
    let o = orders
    left join o on o.id == items.order_id and items.qty * 2 > 4
    select:
        twice = items.qty * 2
        total = items.f + items.g
        region = o.region
    order by items.qty
"""
    qty, f, g = ("`items`.`qty`", "`items`.`f`", "`items`.`g`")
    twice = f"CASE TYPEOF({qty} * 2) WHEN 'real' THEN {_OVERFLOW} ELSE {qty} * 2 END"
    assert _emit(tmp_path, capsys, rows)[0] == (
        "SELECT\n"
        f"    {twice} AS `twice`,\n"
        f"    CASE WHEN ({f} + {g}) {_FINITE} THEN {f} + {g}"
        f" ELSE JSON_EXTRACT('{{}}', CASE WHEN ({f} + {g}) IS NOT NULL"
        " THEN 'Pietto Float overflow' END) END AS `total`,\n"
        "    `o`.`region` AS `region`\n"
        "FROM `items` AS `items`\n"
        "LEFT JOIN `orders` AS `o`"
        f" ON (`o`.`id` = `items`.`order_id`) AND (({twice}) > 4)\n"
        "ORDER BY\n    `items`.`qty` ASC NULLS LAST"
    )
    groups = """query q:
    from items
    let o = orders
    inner join o on o.id == items.order_id
    group by o.region
    select:
        region = o.region
        units = sum(items.qty)
        paid = sum(items.f)
        mean = avg(items.f)
"""
    top = f"SUM({qty} >> 32) + (SUM({qty} & 4294967295) >> 32)"

    def checked(total: str) -> str:
        return (
            f"CASE WHEN {total} {_FINITE} THEN {total} ELSE JSON_EXTRACT('{{}}',"
            f" CASE WHEN COUNT({f}) > 0 THEN 'Pietto Float overflow' END) END"
        )

    assert _emit(tmp_path, capsys, groups)[0] == (
        "SELECT\n"
        "    `o`.`region` AS `region`,\n"
        f"    CASE WHEN {top} BETWEEN -2147483648 AND 2147483647"
        f" THEN (({top}) << 32) | (SUM({qty} & 4294967295) & 4294967295)"
        f" WHEN SUM({qty} >> 32) IS NOT NULL THEN {_OVERFLOW} END AS `units`,\n"
        f"    {checked(f'SUM({f})')} AS `paid`,\n"
        f"    {checked(f'AVG({f})')} AS `mean`\n"
        "FROM `items` AS `items`\n"
        "INNER JOIN `orders` AS `o`"
        " ON `o`.`id` = `items`.`order_id`\n"
        "GROUP BY\n    `o`.`region`"
    )


def test_a_float_window_states_the_place_of_none_and_checks_its_total(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The three calls have one OVER, a named window is written in place, and the order names the
    window output by its position: SQLite finds the output `Mean` for the name `mean`."""
    body = """query q:
    from items
    let base = window(partition by qty)
    let mine = window base(order by g desc nulls first, order_id rows unbounded preceding)
    select:
        qty
        total = sum(f) window mine
        Mean = avg(g) window base
        mean = avg(f) window()
    order by mean desc, qty
"""

    def checked(call: str, field: str, over: str) -> str:
        total = f"{call}(`items`.`{field}`) OVER ({over})"
        return (
            f"CASE WHEN {total} {_FINITE} THEN {total} ELSE JSON_EXTRACT('{{}}',"
            f" CASE WHEN COUNT(`items`.`{field}`) OVER ({over}) > 0"
            " THEN 'Pietto Float overflow' END) END"
        )

    base = "PARTITION BY `items`.`qty`"
    mine = (
        f"{base} ORDER BY `items`.`g` DESC NULLS FIRST, `items`.`order_id` ASC NULLS LAST"
        " ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW"
    )
    assert _emit(tmp_path, capsys, body)[0] == (
        "SELECT\n"
        "    `items`.`qty` AS `qty`,\n"
        f"    {checked('SUM', 'f', mine)} AS `total`,\n"
        f"    {checked('AVG', 'g', base)} AS `Mean`,\n"
        f"    {checked('AVG', 'f', '')} AS `mean`\n"
        "FROM `items`\n"
        "ORDER BY\n    4 DESC NULLS LAST,\n    `items`.`qty` ASC NULLS LAST"
    )


def test_a_check_beside_and_or_or_waits_for_the_left_side(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite computes both sides of an AND or OR, and both bounds of a BETWEEN, that is a value.
    The top parts of a condition stay plain, and so does each of them without a check."""
    body = """query q:
    from items
    where qty > 0 and qty * 2 > 4 and 1 <= qty <= order_id * 2
    select:
        both = qty > 0 and qty * 2 > 4
        one = qty > 0 or abs(qty) + 1 > 4
        range = 1 <= qty <= order_id * 2
        plain = qty > 0 and 1 <= order_id <= 4
"""
    qty, order = ("`items`.`qty`", "`items`.`order_id`")
    positive = f"({qty} > 0)"
    twice = f"((CASE TYPEOF({qty} * 2) WHEN 'real' THEN {_OVERFLOW} ELSE {qty} * 2 END) > 4)"
    size = (
        f"((CASE TYPEOF((ABS({qty})) + 1) WHEN 'real' THEN {_OVERFLOW}"
        f" ELSE (ABS(NULLIF({qty}, -9223372036854775807 - 1))) + 1 END) > 4)"
    )
    upper = (
        f"(CASE TYPEOF({order} * 2) WHEN 'real' THEN {_OVERFLOW} ELSE {order} * 2 END)"
    )
    assert _emit(tmp_path, capsys, body)[0] == (
        "SELECT\n"
        f"    CASE WHEN {positive} = 0 THEN 0 ELSE {positive} AND {twice} END AS `both`,\n"
        f"    CASE WHEN {positive} <> 0 THEN 1 ELSE {positive} OR {size} END AS `one`,\n"
        f"    CASE {qty} BETWEEN 1 AND NULL WHEN 0 THEN 0"
        f" ELSE {qty} BETWEEN 1 AND {upper} END AS `range`,\n"
        f"    {positive} AND ({order} BETWEEN 1 AND 4) AS `plain`\n"
        "FROM `items`\n"
        f"WHERE ({positive} AND {twice}) AND ({qty} BETWEEN 1 AND {upper})"
    )


def test_a_nested_operation_checks_each_operand_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A repeat of a checked operand is plain, so the SQL of a chain grows with the square of
    its length and not with a power of two."""
    sizes = []
    for terms in (50, 100, 200):
        for field, check in (("qty", "TYPEOF("), ("f", "JSON_EXTRACT(")):
            body = f"query q:\n    from items\n    select x = {' + '.join([field] * terms)}\n"
            sql, _ = _emit(tmp_path, capsys, body)
            assert sql.count(check) == terms - 1
            sizes.append(len(sql))
    assert sizes[4] < 5 * sizes[2] and sizes[5] < 5 * sizes[3]


@pytest.mark.parametrize(
    ("value", "checks"),
    [
        ("year(o.day) * 100 + month(o.day)", 0),
        ("-len(o.region) + (1 if qty > 0 else coalesce(month(o.day), 2))", 0),
        ("abs(qty % 7) * 1000 - qty / -2 / 4", 0),
        ("qty / -2 - 9000000000000000000", 1),
        ("qty / -1", 1),
        ("7 / (qty % 3)", 1),
        ("7 / (month(o.day) % 13)", 0),
        ("7 / (month(o.day) % 12)", 1),
        ("-qty", 1),
        ("len(o.region) + qty", 1),
    ],
)
def test_an_int_operation_has_a_check_only_where_its_result_can_leave_range(
    value: str, checks: int, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = (
        "query q:\n    from items\n    let o = orders\n"
        "    inner join o on o.id == items.order_id\n"
        f"    select v = {value.replace('qty', 'items.qty')}\n"
    )
    assert _emit(tmp_path, capsys, body)[0].count("TYPEOF(") == checks


@pytest.mark.parametrize(
    ("value", "error"),
    [
        ("w + (qty * 4 if hit else 0)", "integer overflow"),
        ("(qty * 4 if hit else 0) / w", "integer overflow"),
        ("g + (f * f if hit else 0.0)", "Pietto Float overflow"),
        ("(f * f if hit else 1.0) * g", "Pietto Float overflow"),
    ],
)
def test_an_operand_with_any_runs_its_check_beside_a_none(
    value: str, error: str, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite 3.53 and later do not compute an operand with a subquery beside a NULL."""
    body = (
        "query q:\n    from items\n"
        "    let hit = any(o.id == items.order_id for o in orders)\n"
        "    let w = nullif(items.order_id, 1)\n"
        f"    select v = {value}\n"
    )
    sql, _ = _emit(tmp_path, capsys, body)
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE orders (id INTEGER, region TEXT, at TEXT, day TEXT) STRICT;"
            "CREATE TABLE items (order_id INTEGER, qty INTEGER, f REAL, g REAL, seen TEXT) STRICT;"
            "INSERT INTO items VALUES (1, 4611686018427387904, 1e300, NULL, '');"
        )
        assert connection.execute(sql).fetchall() == [(None,)]
        connection.execute("INSERT INTO orders VALUES (1, '', '', '')")
        with pytest.raises(sqlite3.Error, match=error):
            connection.execute(sql).fetchall()


def test_the_minus_of_a_float_counts_as_the_one_level_that_its_sql_takes(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """383 are the most that the expansion of `let` names takes, in 0.2.7 too."""
    lets = "".join(f"    let v{n} = -v{n - 1}\n" for n in range(1, 384))
    body = f"query q:\n    from items\n    let v0 = f\n{lets}    select v = v383\n"
    sql, reason = _emit(tmp_path, capsys, body)
    assert (reason, sql.count("-1.0 * ")) == ("", 383)


def test_bindings_that_sqlite_reads_as_one_name_are_renamed(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = """query q:
    from items
    let O = orders
    let o = orders
    inner join O on O.id == items.order_id
    inner join o on o.id == O.id
    select first = O.region, second = o.region
"""
    sql, _ = _emit(tmp_path, capsys, body)
    assert "INNER JOIN `orders` AS `O` ON `O`.`id` = `items`.`order_id`" in sql
    assert "INNER JOIN `orders` AS `o_2` ON `o_2`.`id` = `O`.`id`" in sql
    assert "`O`.`region` AS `first`,\n    `o_2`.`region` AS `second`" in sql


def _nested(first: str, step: str, levels: int) -> str:
    """The row lets `v0` to `v<levels>`, each the step over the one before."""
    values = [first, *(step.format(f"v{level}") for level in range(levels))]
    return "".join(f"let v{level} = {let}\n    " for level, let in enumerate(values))


def test_a_float_negation_takes_one_level(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """That of an Int is checked, and takes three of SQLite's 1000."""
    query = "query q:\n    from items\n    {}select x = v380\n"
    assert _emit(tmp_path, capsys, query.format(_nested("f", "-{}", 380)))[0]
    refused = _emit(tmp_path, capsys, query.format(_nested("qty", "-{}", 380)))
    assert refused == ("", _LEVELS)


def test_only_the_conditions_that_sqlite_joins_share_its_levels(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """It moves each ON, and the tests of a HAVING that read only keys, to the WHERE
    condition: a SELECT item, or a WHERE beside tests of an aggregate, stays as long."""
    long = " + ".join(["qty"] * 320)
    query = (
        "query q:\n    from items\n    {}group by order_id\n    select:\n"
        "        k = order_id\n        n = {}\n    having {}\n"
    )
    keys, counts = (" and ".join(f"{name} != {i}" for i in range(30)) for name in "kn")
    where = f"where {long} > 3\n    "
    assert _emit(tmp_path, capsys, query.format("", f"sum({long})", keys))[0]
    assert _emit(tmp_path, capsys, query.format(where, "count()", counts))[0]
    refused = _emit(tmp_path, capsys, query.format(where, "count()", keys))
    assert refused == ("", _LEVELS)
    joined = "query q:\n    from items\n    " + "".join(
        f"let o{n} = orders\n    left join o{n} on o{n}.id == items.order_id\n    "
        for n in range(30)
    )
    long = " + ".join(["items.qty"] * 320)
    assert _emit(tmp_path, capsys, f"{joined}select x = {long}\n")[0]
    refused = _emit(
        tmp_path, capsys, f"{joined}where {long} > 3\n    select items.qty\n"
    )
    assert refused == ("", _LEVELS)


_LEVELS = (
    "SQLite reads at most 1000 levels in one expression, and each checked operation "
    "takes three; write a shorter expression"
)
_DEEP = (
    "SQLite's parser has 2500 places for the open parts of a statement, and each check, "
    "call or test inside another takes several; write a shorter expression"
)


def _asof_beside(joins: int) -> str:
    """The lines of a query with an asof JOIN and `joins` others after it."""

    names = [f"o{n}" for n in range(joins)]
    return "\n    ".join(
        [
            *(f"let {name} = orders" for name in ("o", *names)),
            "asof left join o on o.id == items.order_id and items.seen >= o.at",
            *(f"cross join {name}" for name in names),
            "select x = o.id",
        ]
    )


def test_an_asof_join_takes_more_of_the_64_tables_than_its_own(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The row before its derived table is a table of the SELECT too, and so is that before another
    JOIN, also beside those of a query that SQLite would write into it."""
    last = _asof_beside(61).split("\n    ")
    last.insert(-1, last.pop(62))
    names = [f"o{n}" for n in range(60)]
    wide = "\n    ".join(
        [
            "query wide:\n    from orders",
            *(f"let {name} = orders" for name in names),
            *(f"inner join {name} on {name}.id == orders.id" for name in names),
            "select orders.id\n\n",
        ]
    )
    read = _asof_beside(1).replace("let o0 = orders", "let o0 = wide")
    for above, lines, more in (
        ("", _asof_beside(60), 1),
        ("", "\n    ".join(last), 0),
        (wide, read.replace("cross join o0", "inner join o0 on o0.id == o.id"), 1),
    ):
        body = f"{above}query q:\n    from items\n    {lines}\n"
        sql, reason = _emit(tmp_path, capsys, body)
        assert not reason and sql.count("CROSS JOIN (SELECT 1)") == more
        with closing(sqlite3.connect(":memory:")) as database:
            database.execute("CREATE TABLE items (order_id INT, seen TEXT)")
            database.execute("CREATE TABLE orders (id INT, at TEXT)")
            assert database.execute(sql).fetchall() == []


@pytest.mark.parametrize("kind", ["left", "inner"])
@pytest.mark.parametrize("analyzed", ["now", "at one sale"])
def test_an_asof_join_searches_its_rows_where_sqlite_expects_one_sale(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str, analyzed: str
) -> None:
    """The statistics give one sale for an id, and one id has 167 of 2,000. SQLite then read the
    whole derived table for each sale."""
    body = _SALES.format(kind, "    where sales.id == 0\n").replace("first", "q")
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    rows = [
        (n, 1, f"2024-01-{n // 1440 + 1:02} {n // 60 % 24:02}:{n % 60:02}:00.000000")
        for n in range(2_000)
    ]
    sales = [(n if n % 12 else 0, *row) for n, *row in rows]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE sales (id INT, product INT, at TEXT)")
        database.execute("CREATE TABLE prices (id INT, product INT, since TEXT)")
        database.execute("CREATE INDEX a ON sales(id)")
        database.executemany("INSERT INTO prices VALUES (?, ?, ?)", rows)
        database.executemany("INSERT INTO sales VALUES (?, ?, ?)", sales[:1])
        if analyzed != "now":
            database.execute("ANALYZE")
        database.executemany("INSERT INTO sales VALUES (?, ?, ?)", sales[1:])
        if analyzed == "now":
            database.execute("ANALYZE")
        steps = count(1)
        database.set_progress_handler(lambda: next(steps) > 1_000, 1_000)
        assert len(database.execute(sql).fetchall()) == 167


def test_an_asof_join_beside_a_full_join_keeps_each_tied_latest_row(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """The rows break the declared unique. A NULL key matches nothing, a `Bytes` key compares by
    its bytes, and no alias of the SQL is the binding in another case."""
    body = """shape Reading:
    id: Int
    next: Int
    mark: Bytes | None
    at: Timestamp
shape Rule:
    mark: Bytes | None
    at: Timestamp
    v: Int | None
    latest = unique(mark, at)

source readings: Reading = sqlite.table("readings")
source rules: Rule = sqlite.table("rules")

query q:
    from readings
    let r = readings
    let __PIETTO_latest = rules
    full join r on r.id == readings.next
    asof left join __PIETTO_latest on r.mark == __PIETTO_latest.mark and r.at >= __PIETTO_latest.at
    select:
        id = readings.id
        r = r.id
        v = __PIETTO_latest.v
        at = __PIETTO_latest.at
"""
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason and ") AS `__pietto_latest2`\n" in sql
    days = [f"2024-02-{day} 00:00:00.000000" for day in range(10, 14)]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute(
            "CREATE TABLE readings (id INTEGER, next INTEGER, mark BLOB, at TEXT)"
        )
        database.execute("CREATE TABLE rules (mark BLOB, at TEXT, v INTEGER)")
        database.executemany(
            "INSERT INTO readings VALUES (?, ?, ?, ?)",
            [(1, 2, b"a", days[2]), (2, 9, b"A", days[2]), (3, 2, None, days[2])],
        )
        database.executemany(
            "INSERT INTO rules VALUES (?, ?, ?)",
            [
                (b"A", days[1], 1),
                (b"A", days[2], 2),
                (b"A", days[2], 3),
                (b"A", days[3], 4),
                (b"a", days[0], None),
                (None, days[1], 5),
            ],
        )
        rows = database.execute(sql).fetchall()
    assert sorted(rows, key=repr) == sorted(
        [
            *((id, 2, v, days[2]) for id in (1, 3) for v in (2, 3)),
            (2, None, None, None),
            (None, 1, None, days[0]),
            (None, 3, None, None),
        ],
        key=repr,
    )


_SALES = """shape Sale:
    id: Int
    product: Int
    at: Timestamp
shape Price:
    id: Int
    product: Int
    since: Timestamp
    price_key = unique(product, since)
shape Label:
    id: Int
    name: Text
    label_key = unique(id)

source sales: Sale = sqlite.table("sales")
source prices: Price = sqlite.table("prices")
source labels: Label = sqlite.table("labels")

query first:
    from sales
    let price = prices
    let label = labels
    asof {} join price on sales.product == price.product and sales.at >= price.since
{}    select:
        sales.id
        sales.product
        sales.at
        price = price.id
"""


@pytest.mark.parametrize(
    ("tail", "reader", "rows"),
    [
        ("", "", 2_000),
        ("    where price.product == 1\n", "", 2_000),
        ("    where price.product == 1 and sales.at >= price.since\n", "", 2_000),
        ("    where price.id == 7\n", "", 1),
        *(
            (
                f'    {kind} join label on label.id == price.id\n    where label.name == "x"\n',
                "",
                1_000,
            )
            for kind in ("inner", "left")
        ),
        ("", "    from first\n    where price == 7\n    select id\n", 1),
        (
            "",
            "    from prices\n    let f = first\n    inner join f on f.price == prices.id\n"
            "    select f.id\n",
            2_000,
        ),
        (
            "",
            "    from first\n    let price = prices\n    asof left join price"
            " on first.product == price.product and first.at >= price.since\n"
            "    select first.id, price = price.id\n",
            2_000,
        ),
        (
            "",
            "    let keyed:\n        from sales\n        select id, product = product + 0, at\n"
            "    from keyed\n    let price = prices\n    asof left join price"
            " on keyed.product == price.product and keyed.at >= price.since\n"
            "    select keyed.id, price = price.id\n",
            2_000,
        ),
    ],
    ids=[
        "alone",
        "a key",
        "a key and a time",
        "a value",
        "a later join",
        "a later left join",
        "a value above",
        "a join above",
        "a second asof join",
        "a computed key",
    ],
)
@pytest.mark.parametrize("kind", ["left", "inner"])
def test_an_asof_join_never_pairs_its_inputs_by_their_keys_alone(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    tail: str,
    reader: str,
    rows: int,
    kind: str,
) -> None:
    """2,000 sales and 2,000 prices of one product make 4,000,000 such pairs, and with 1,000
    labels of one name 2,000,000, whatever indexes and statistics lead SQLite to them."""
    body = _SALES.format(kind, tail) + (f"\nquery q:\n{reader}" if reader else "")
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    product = "CREATE INDEX a ON prices(product)"
    moment = "CREATE UNIQUE INDEX b ON prices(product, since)"
    others = (
        "CREATE INDEX c ON sales(product, at)",
        "CREATE INDEX d ON prices(id)",
    )
    bags = []
    for indexes in ((), (product,), (moment,), others, (product, moment, *others)):
        with closing(sqlite3.connect(":memory:")) as database:
            for table, name, second in (("sales", "at", 30), ("prices", "since", 0)):
                database.execute(f"CREATE TABLE {table} (id INT, product INT, {name})")
                moments = (
                    f"2024-01-{n // 1440 + 1:02} {n // 60 % 24:02}:{n % 60:02}:{second:02}.000000"
                    for n in range(2_000)
                )
                database.executemany(
                    f"INSERT INTO {table} VALUES (?, 1, ?)", enumerate(moments)
                )
            database.execute("CREATE TABLE labels (id INT, name TEXT)")
            names = ((n, f"n{n}" if n % 2 else "x") for n in range(2_000))
            database.executemany("INSERT INTO labels VALUES (?, ?)", names)
            for index in (
                "CREATE UNIQUE INDEX e ON labels(id)",
                "CREATE INDEX f ON labels(name)",
                *indexes,
            ):
                database.execute(index)
            for _ in range(2):
                steps = count(1)
                # SQLite stops at the first true answer.
                database.set_progress_handler(lambda: next(steps) > 2_000, 1_000)
                bags.append(sorted(database.execute(sql).fetchall()))
                database.execute("ANALYZE")
    # The latest price of a sale has the number of the sale.
    assert len(bags[0]) == rows and all(row[0] == row[-1] for row in bags[0])
    assert all(bag == bags[0] for bag in bags)


@pytest.mark.parametrize(("kind", "last"), [("left", "full"), ("inner", "right")])
def test_an_asof_join_between_an_or_and_a_full_join_searches_its_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str, last: str
) -> None:
    """SQLite uses no index for a test behind a `+`. The names of the SQL's own subqueries are no
    outputs of a SELECT that can compute them, for which a test needs one."""
    either = (
        "    inner join label on label.id == sales.id or label.id == sales.product\n"
    )
    tail = f"    let late = sales\n    {last} join late on late.id == sales.id\n"
    body = _SALES.format(kind, tail).replace("    asof", f"{either}    asof")
    sql, reason = _emit(tmp_path, capsys, body.replace("first", "q"))
    assert not reason
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE sales (id INT, product INT, at TEXT)")
        database.execute("CREATE TABLE prices (id INT, product INT, since TEXT)")
        database.execute("CREATE TABLE labels (id INTEGER PRIMARY KEY, name TEXT)")
        for table in ("sales", "prices"):
            database.executemany(
                f"INSERT INTO {table} VALUES (?, 0, ?)",
                (
                    (n, f"2024-01-01 {n // 60:02}:{n % 60:02}:00.000000")
                    for n in range(1, 1_001)
                ),
            )
        database.executemany(
            "INSERT INTO labels VALUES (?, 'x')", ((n,) for n in range(1, 1_001))
        )
        database.execute("CREATE INDEX a ON sales(id)")
        database.execute("CREATE UNIQUE INDEX b ON prices(product, since)")
        # Every pair of a sale and a price takes more than 5,000,000 steps.
        steps = count(1)
        database.set_progress_handler(lambda: next(steps) > 1_000, 1_000)
        rows = database.execute(sql).fetchall()
    # The latest price of a sale has the number of the sale.
    assert len(rows) == 1_000 and all(row[0] == row[-1] for row in rows)


def test_the_keys_and_time_of_an_asof_join_have_names_of_their_own(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite reads `K1` and `k1` as one name, and `RULE` and `rule`."""
    body = """shape Rule:
    code: Int
    K1: Int
    k1_2: Int
    t: Timestamp
    rule_key = unique(code, t)

source rules: Rule = sqlite.table("rules")

query q:
    from rules
    let rule = rules
    let RULE = rules
    inner join rule on rule.code == rules.code
    asof left join RULE on rules.code == RULE.code and rule.t >= RULE.t
    select a = RULE.K1, b = RULE.k1_2, c = RULE.t
"""
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason and "`k1_3`, `__pietto_latest`.`t` AS `t_2`" in sql
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE rules (code INT, K1 INT, k1_2 INT, t TEXT)")
        database.execute("INSERT INTO rules VALUES (1, 2, 3, '2024-01-01')")
        assert database.execute(sql).fetchall() == [(2, 3, "2024-01-01")]


@pytest.mark.parametrize("fields", [1_996, 1_997])
def test_the_keys_and_time_of_an_asof_join_are_columns_more(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], fields: int
) -> None:
    """The derived table has the key and the time of each side beside the `fields`."""
    names = [f"f{n}" for n in range(fields)]
    body = "shape Wide:\n    k: Int\n    t: Timestamp\n    wide_key = unique(k, t)\n"
    body += "".join(f"    {name}: Int\n" for name in names)
    body += """
source wide: Wide = sqlite.table("wide")

query q:
    from items
    let w = wide
    asof left join w on w.k == items.qty and items.seen >= w.t
    select:
"""
    body += "".join(f"        w.{name}\n" for name in names)
    sql, reason = _emit(tmp_path, capsys, body)
    if fields > 1_996:
        assert reason == (
            "SQLite reads at most 2000 columns from one table; the keys and the time of "
            "an asof JOIN count beside the fields that the query reads"
        )
        return
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE items (qty INT, seen TEXT)")
        database.execute(f"CREATE TABLE wide (k INT, t TEXT, {', '.join(names)})")
        assert not reason and database.execute(sql).fetchall() == []


@pytest.mark.parametrize(
    ("test", "found"),
    [
        ("qty == f", [1, 2]),
        ("f != qty", [3]),
        ("f > qty", []),
        ("qty > f", [3]),
        ("f <= qty <= f", [1, 2]),
        ("2 <= qty <= f", [1, 2]),
        # Two Ints compare exactly, which one BETWEEN of Floats would not.
        ("9007199254740993 <= qty <= f", [2]),
        ("f <= qty <= 9007199254740992", [1, 3]),
        ("not (qty < 9007199254740993 <= f) and 9007199254740992 <= qty <= f", [2]),
        ("qty <= 9007199254740992 <= f", [1]),
        ("f >= qty >= 9007199254740993", [2]),
        ("order_id + 9007199254740991 <= qty <= f", [1, 2]),
        ("order_id + 9007199254740992 <= qty <= f", []),
        ("same_value(qty, f)", [1, 2, 4]),
        ("qty * 2 == f + f", [1, 2]),
    ],
)
def test_an_int_beside_a_float_compares_as_its_nearest_float(
    test: str, found: list[int], tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """As on every other target. SQLite's own comparison of an integer with a REAL is exact."""
    body = f"query q:\n    from items\n    where {test}\n    select v = order_id\n"
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE items (order_id INTEGER, qty INTEGER, f REAL)")
        database.executemany(
            "INSERT INTO items VALUES (?, ?, ?)",
            [
                (1, 2**53, 2.0**53),
                (2, 2**53 + 1, 2.0**53),
                (3, 2, 1.5),
                (4, None, None),
            ],
        )
        assert sorted(v for (v,) in database.execute(sql)) == found


_YET = "SQLite single-file SQL has no {} yet"


@pytest.mark.parametrize(
    ("body", "reason"),
    [
        ("select x = f % 2.0", _YET.format("Float % Float")),
        *(
            (
                f"select x = {value}",
                _YET.format(form) + "; convert to Float, such as Float(1.5)",
            )
            for value, form in (("-1.5", "- Decimal"), ("qty * 1.5", "Int * Decimal"))
        ),
        (
            "let o = orders\n    asof left join o on o.id == items.order_id"
            " and o.day == items.seen and items.seen >= o.at\n    select x = o.id",
            "SQLite single-file SQL compares only values of one type; "
            "this comparison has Date and Timestamp",
        ),
        (_asof_beside(61), "SQLite joins at most 64 tables in one SELECT"),
        (
            "select:\n        x = max(qty) window(order by qty range between 1 preceding and current row)",
            _YET.format("window frame of `range` with an offset"),
        ),
        (
            "select:\n        x = count(qty) window(order by order_id rows between unbounded preceding"
            " and current row exclude current row)",
            _YET.format("window frame with an `exclude`"),
        ),
        (
            "select:\n        x = lag(qty) ignore nulls window(order by order_id)",
            _YET.format("window lag with `ignore nulls` or `from last`"),
        ),
        ("select n = median(qty)", _YET.format("aggregate median")),
        *(
            (
                f'select x = lpad(Text(qty), {width}, "0")',
                "SQLite single-file SQL has `lpad` only with a literal width from 0 to 256 "
                "and a literal fill character",
            )
            for width in ("257", "-1", "order_id")
        ),
        (
            "select n = count_distinct(qty, order_id)",
            _YET.format("aggregate count_distinct of several values"),
        ),
        ("select n = first(qty, order by order_id)", _YET.format("aggregate first")),
        *(
            (
                f"select:\n        x = avg(f) window(order by qty, order_id rows between {frame})",
                "SQLite single-file SQL has a window sum of a Float, and an avg, only over "
                "the frame from unbounded preceding to current row or unbounded following",
            )
            for frame in (
                "1 preceding and current row",
                "unbounded preceding and 1 following",
            )
        ),
        (
            "let o = orders\n    full join o on o.id * 2 == items.order_id\n"
            "    select x = o.id",
            "SQLite FULL JOIN",
        ),
        (
            "".join(f"let o{n} = orders\n    " for n in range(64))
            + "".join(f"cross join o{n}\n    " for n in range(64))
            + "select x = items.qty",
            "SQLite joins at most 64 tables in one SELECT",
        ),
        (
            f"select x = {' + '.join(['qty'] * 340)}",
            _LEVELS,
        ),
        (_nested("qty + 1 > 2", "(f > 1.0 and {})", 370) + "select x = v370", _DEEP),
        (
            _nested("qty + 1 > 2", "(f > 1.0 or {})", 370)
            + "where v370\n    select qty",
            _DEEP,
        ),
        (
            _nested("qty", "qty + (1 if qty <= order_id <= {} else 0)", 125)
            + "select x = v125",
            _DEEP,
        ),
        (
            # SQLite adds each test of a key to the WHERE.
            f"where {' + '.join(['qty'] * 319)} > 3\n    group by qty\n"
            "    select qty, k = count()\n    having "
            + " and ".join(f"qty > {n}" for n in range(30)),
            _LEVELS,
        ),
    ],
)
def test_forms_outside_the_subset_are_refused_by_name(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], body: str, reason: str
) -> None:
    named = "query named:\n    from orders\n    select id\n\n"
    sql, message = _emit(
        tmp_path, capsys, f"{named}query q:\n    from items\n    {body}\n"
    )
    assert not sql and message.startswith(reason), message


def test_a_relation_that_is_read_is_a_cte_of_its_readers(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A CTE is computed once where SQLite would compute it for each row of its reader, or run
    a check of a row that it drops, and a computed column that a JOIN compares keeps its type,
    without which SQLite builds no index for the JOIN. It holds the outputs that they read."""
    per_order = """table per_order:
    from items
    group by order_id
    select:
        order_id
        lines = count()

"""
    read = per_order + "query q:\n    from per_order\n    select lines\n"
    cte = (
        "SELECT\n    COUNT(*) AS `lines`\n"
        "FROM `items`\nGROUP BY\n    `items`.`order_id`"
    )
    assert _emit(tmp_path, capsys, read)[0] == (
        f"WITH `per_order` AS (\n{cte}\n)\n"
        "SELECT\n    `per_order`.`lines` AS `lines`\nFROM `per_order`"
    )
    joined = """table next_order:
    from orders
    select:
        k = id + 1
        region

query q:
    from items
    inner join next_order on next_order.k == items.order_id
    select region = next_order.region
"""
    sql, _ = _emit(tmp_path, capsys, joined)
    checked = f"CASE TYPEOF(`orders`.`id` + 1) WHEN 'real' THEN {_OVERFLOW} ELSE `orders`.`id` + 1 END"
    assert sql.startswith(
        "WITH `next_order` AS MATERIALIZED (\n"
        f"SELECT\n    CAST({checked} AS INTEGER) AS `k`,\n"
    )
    assert "\nINNER JOIN `next_order` AS `next_order` ON `next_order`.`k`" in sql


@pytest.mark.parametrize(
    ("totals", "after", "once"),
    [
        ("n = sum(v)", "", False),
        ("n = sum(v), m = sum(v * g)", "", True),
        ("n = sum(v), m = sum(v * g)", "    having n > 0.0\n", True),
        ("n = sum(v), m = sum(v * g)", "    having qty > 0 and n > 0.0\n", False),
        ("n = sum(v), m = sum(v * g)", "    order by qty\n    limit 1\n", False),
        ("n = sum(v), m = sum(v * g)", "    order by n, qty\n    limit 1\n", True),
    ],
)
def test_a_checked_value_that_totals_repeat_is_computed_once(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    totals: str,
    after: str,
    once: bool,
) -> None:
    """SQLite writes `v` into each place of a total and its check, which takes up to three times
    as long as one CTE of its values, but finds the rows of a key in an index there."""
    sql, reason = _emit(
        tmp_path,
        capsys,
        "table parts:\n    from items\n    select qty, g, v = f * (1.0 - g)\n\n"
        "query q:\n    from parts\n    group by qty\n"
        f"    select qty, {totals}\n{after}",
    )
    assert not reason
    assert sql.startswith("WITH `parts` AS MATERIALIZED (") is once, sql


GUARDED = "".join(f"        x{i} = sum(v if g > {i}.0 else None)\n" for i in range(8))


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "table parts:\n    from items\n    select qty, g, v = 1.0 / g\n\n"
            "query q:\n    from parts\n    group by qty\n"
            f"    select:\n        qty\n{GUARDED}",
            [(1, 2.0, *[0.0] * 7), (2, *[0.25] * 4, *[0.0] * 4)],
        ),
        # SQLite may write a value with a guarded check into its reader up to a higher size.
        (
            "table r0:\n    from items\n    select qty, g, v0 = 1.0 / g\n\n"
            + "".join(
                f"table r{n}:\n    from r{n - 1}\n    select qty, g, v{n} = v{n - 1} / g\n\n"
                for n in range(1, 4)
            )
            + "query q:\n    from r3\n    group by qty\n"
            "    select qty, x = sum(v3 if g > 0.0 else None)\n",
            [(1, 16.0), (2, 0.00390625)],
        ),
    ],
)
def test_totals_never_run_the_check_of_a_value_that_they_guard(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected: list[tuple[Any, ...]],
) -> None:
    """A CTE computed once runs its checks for every row, 1.0 / 0.0 here."""
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE items (order_id INTEGER, qty INTEGER, f REAL, g REAL, seen TEXT) STRICT"
        )
        connection.executemany(
            "INSERT INTO items (qty, g) VALUES (?, ?)", [(1, 0.0), (1, 0.5), (2, 4.0)]
        )
        assert sorted(connection.execute(sql)) == expected


def test_an_order_by_runs_no_check_for_a_row_that_a_qualify_leaves_out(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sql, reason = _emit(
        tmp_path,
        capsys,
        "table known:\n    from items\n    group by qty\n    select qty, n = count()\n\n"
        "query q:\n    from items\n"
        "    let v = any(k.qty == items.qty / items.order_id for k in known)\n"
        "    select:\n        qty\n        w = rank() window(order by qty)\n"
        "    qualify w <= 2\n    order by v, qty\n",
    )
    assert not reason
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE items (order_id INTEGER, qty INTEGER, f REAL, g REAL, seen TEXT) STRICT;"
            "INSERT INTO items (order_id, qty) VALUES (1, 1), (1, 2), (0, 3);"
        )
        assert connection.execute(sql).fetchall() == [(1, 1), (2, 2)]


@pytest.mark.parametrize("kind", ("right", "full"))
@pytest.mark.parametrize(
    "test", ("orders.shop is None", "orders.shop is None or orders.shop == 9")
)
def test_a_qualify_by_an_output_keeps_the_partners_of_a_join_behind_an_or(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], test: str, kind: str
) -> None:
    """SQLite takes the test of a window's key into the SELECT and copies it into each branch of the
    `or`, where it leaves out the partners."""
    body = (
        "query result:\n    from orders\n    let late = orders\n    inner join stock"
        " on orders.amount == stock.amount or orders.wanted == stock.wanted\n"
        f"    {kind} join late on late.id == orders.shop\n    select:\n        late.id\n"
        f"        alone = {test}\n        n = count() window(partition by orders.shop)\n"
        "    qualify alone and n < 9\n"
    )
    sql = _last_sql(tmp_path, capsys, body, sqlite.WANTED_HEADER)
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript(
            "CREATE TABLE orders (id INTEGER, amount INTEGER, wanted INTEGER, shop INTEGER);"
            "INSERT INTO orders VALUES (1, 10, NULL, 1), (2, NULL, 7, 2), (3, NULL, NULL, 1);"
            "CREATE TABLE stock (id INTEGER, amount INTEGER, wanted INTEGER, shop INTEGER);"
            "INSERT INTO stock VALUES (1, 10, NULL, 0), (2, 11, 7, 0);"
            "CREATE INDEX amounts ON stock (amount);"
            "CREATE INDEX wants ON stock (wanted);"
        )
        assert connection.execute(sql).fetchall() == [(3, 1, 1)], sql


@pytest.mark.parametrize("value", ['"x" if v else None', "region if v else None"])
def test_a_string_agg_takes_no_conditional_over_an_any_test(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], value: str
) -> None:
    body = (
        "table known:\n    from items\n    group by qty\n    select qty, n = count()\n\n"
        "query q:\n    from orders\n"
        "    let v = any(k.qty == orders.id for k in known)\n    group by day\n"
        f'    select day, t = string_agg({value}, ",", order by id)\n'
    )
    assert _emit(tmp_path, capsys, body)[1]


@pytest.mark.parametrize(("tests", "refused"), [(24, False), (25, True)])
def test_any_tests_inside_one_another_add_up_their_levels(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], tests: int, refused: bool
) -> None:
    """SQLite counts those of each on top of the levels around it."""
    test = f"o{tests}.id == o{tests - 1}.id"
    for n in range(tests - 1, 0, -1):
        around = f"o{n - 1}" if n > 1 else "orders"
        test = f"o{n}.id == {around}.id and any({test} for o{n + 1} in orders)"
    body = f"query q:\n    from orders\n    where any({test} for o1 in orders)\n"
    sql, reason = _emit(tmp_path, capsys, f"{body}    select id\n")
    if refused:
        assert reason == (
            "SQLite reads at most 1000 levels in one expression, and counts those of "
            "each any(...) again for the one that holds it; write a shorter test or nest fewer of them"
        )
    else:
        with closing(sqlite3.connect(":memory:")) as connection:
            connection.execute("CREATE TABLE orders (id INTEGER)")
            assert connection.execute(sql).fetchall() == []


KNOWN_TEST = "any(k.qty == items.order_id for k in known)"


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            f"table seen_items:\n    from items\n    select qty, v = {KNOWN_TEST}\n\n"
            "query q:\n    from seen_items\n    group by qty\n"
            "    select qty, n = sum(1 for s in group if s.v)\n",
            [(1, 1), (2, 1)],
        ),
        (
            f"query q:\n    from items\n    select:\n        qty\n        v = not {KNOWN_TEST}\n"
            "        w = rank() window(order by order_id)\n",
            [(1, 0, 1), (1, 1, 3), (2, 0, 1)],
        ),
        (
            f"query q:\n    from items\n    let v = {KNOWN_TEST}\n    select qty, v\n"
            "    qualify row_number() window(partition by qty order by order_id) == 1\n",
            [(1, 1), (2, 1)],
        ),
        (
            f"table seen_items:\n    from items\n    select order_id, qty, v = {KNOWN_TEST}\n\n"
            "query q:\n    from seen_items\n    where order_id < 9\n    group by qty\n"
            "    select qty, n = sum(1 for s in group if s.v), rows = count()\n",
            [(1, 1, 2), (2, 1, 1)],
        ),
        (
            f"table seen_items:\n    from items\n    select order_id, qty, v = {KNOWN_TEST}\n\n"
            "query q:\n    from seen_items\n    left join orders on orders.id == seen_items.order_id\n"
            "    where orders.id > 0\n    group by orders.id\n"
            "    select id = orders.id, n = max(seen_items.qty if seen_items.v else None)\n",
            [(1, 2), (3, None)],
        ),
        (
            f"table seen_items:\n    from items\n    select qty, v = {KNOWN_TEST}\n\n"
            "query q:\n    from seen_items\n    group by qty\n"
            "    select qty, n = sum(1 for s in group if s.v)\n    order by qty\n    limit 1\n",
            [(1, 1)],
        ),
        (
            f"query q:\n    from items\n    let v = {KNOWN_TEST}\n    where order_id < 9\n"
            "    group by qty\n    select qty, n = sum(1 if v else 0)\n",
            [(1, 1), (2, 1)],
        ),
        (
            "query q:\n    from items\n    inner join orders on orders.id == items.order_id\n"
            f"    let v = {KNOWN_TEST}\n    group by items.qty\n"
            "    select items.qty, n = sum(1 if v else 0)\n",
            [(1, 1), (2, 1)],
        ),
        (
            f"query q:\n    from items\n    let v = {KNOWN_TEST}\n    group by qty\n"
            "    select qty, n = count()\n    having sum(1 if v else 0) > 0\n",
            [(1, 2), (2, 1)],
        ),
        (
            f"query q:\n    from items\n    let v = {KNOWN_TEST}\n    select:\n        qty\n"
            "        w = row_number() window(order by order_id, qty)\n    order by v, qty\n",
            [(1, 1), (1, 3), (2, 2)],
        ),
    ],
)
def test_a_test_of_a_cte_finds_its_rows_by_an_index_beside_windows_and_totals(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    expected: list[tuple[int, ...]],
) -> None:
    """SQLite builds an index over a CTE while it reads the rows of a SELECT, and none for what it
    computes after a window or inside a total."""
    sql, reason = _emit(
        tmp_path,
        capsys,
        "table known:\n    from items\n    group by qty\n    select qty, n = count()\n\n"
        + body,
    )
    assert not reason
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE items (order_id INTEGER, qty INTEGER, f REAL, g REAL, seen TEXT) STRICT"
        )
        connection.executemany(
            "INSERT INTO items (order_id, qty) VALUES (?, ?)", [(1, 1), (3, 1), (1, 2)]
        )
        connection.executescript(
            "CREATE TABLE orders (id INTEGER, region TEXT, at TEXT, day TEXT) STRICT;"
            "INSERT INTO orders (id) VALUES (1), (3)"
        )
        assert sorted(connection.execute(sql)) == expected
        plan = [row[3] for row in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
    assert any("USING AUTOMATIC" in step and "(qty=?)" in step for step in plan), plan


def test_totals_store_no_cte_for_a_test_without_an_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite reads all rows of `<`, also with the CTE computed once for the `==` beside it."""
    sql, reason = _emit(
        tmp_path,
        capsys,
        "table known:\n    from items\n    group by qty\n    select qty, n = count()\n\n"
        f"table seen_items:\n    from items\n    select qty, v = {KNOWN_TEST},"
        " w = any(k.qty < items.order_id for k in known)\n\n"
        "query q:\n    from seen_items\n    group by v\n"
        "    select v, n = sum(1 for s in group if s.w)\n",
    )
    assert not reason
    assert "`seen_items` AS (" in sql, sql


@pytest.mark.parametrize(
    ("where", "once"), [("qty > 1", False), ("qty > 1 and v > 0.0", True)]
)
def test_only_a_test_of_a_checked_value_keeps_a_cte_apart(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], where: str, once: bool
) -> None:
    """SQLite computes an output only for the rows that pass the tests of both."""
    sql, reason = _emit(
        tmp_path,
        capsys,
        "table some:\n    from items\n    where order_id > 0\n    select qty, v = 1.0 / f\n\n"
        f"query q:\n    from some\n    where {where}\n    select qty, v\n",
    )
    assert not reason
    assert ("AS MATERIALIZED" in sql) is once
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute(
            "CREATE TABLE items (order_id INTEGER, qty INTEGER, f REAL, g REAL, seen TEXT) STRICT"
        )
        connection.executemany(
            "INSERT INTO items (order_id, qty, f) VALUES (?, ?, ?)",
            [(1, 2, 0.5), (0, 2, 0.0), (3, 1, 4.0)],
        )
        assert connection.execute(sql).fetchall() == [(2, 2.0)]


@pytest.mark.parametrize(("joins", "once"), [(5, True), (6, False)])
def test_a_cte_of_many_tables_keeps_the_order_of_its_joins(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], joins: int, once: bool
) -> None:
    """Alone, SQLite can join seven tables in an order that takes much longer."""
    body = "table parts:\n    from items\n"
    for n in range(joins):
        body += (
            f"    let o{n} = orders\n    inner join o{n} on o{n}.id == items.order_id\n"
        )
    body += (
        "    select items.qty, items.g, v = items.f * (1.0 - items.g)\n\n"
        "query q:\n    from parts\n    group by qty\n"
        "    select qty, n = sum(v), m = sum(v * g)\n"
    )
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    assert ("AS MATERIALIZED" in sql) is once


def test_a_cte_hides_no_table_and_a_statement_no_output(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite compares names without case, and a CTE hides the table of its name."""
    shape = "shape Row:\n    id: Int\n\n"
    source = 'source rows: Row = sqlite.table("Picked")\n'
    body = """table picked:
    from rows
    where id > 1
    select id

query q:
    from picked
    cross join rows
    select a = picked.id, b = rows.id
"""
    path = tmp_path / "hidden.pietto"
    path.write_text(shape + source + body, encoding="utf-8")
    command = ["emit-sql", str(path), "--dialect", "sqlite", "--format=json"]
    assert cli.main(command) == 0
    sql = json.loads(capsys.readouterr().out)["artifacts"][-1]["sql"]
    with closing(sqlite3.connect(":memory:")) as database:
        database.execute("CREATE TABLE Picked (id INTEGER)")
        database.executemany("INSERT INTO Picked VALUES (?)", [(1,), (2,)])
        assert sorted(database.execute(sql).fetchall()) == [(2, 1), (2, 2)]

    twins = """table twins:
    from orders
    select:
        id
        ID = id + 1

query q:
    from twins
    select ID
"""
    sql, reason = _emit(tmp_path, capsys, twins)
    assert not sql and reason == (
        "SQLite reads the outputs id and ID of a derived table as one name; rename one of them"
    )


_RATES = """shape Rate:
    order_id: Int
    {0}: Int
    since: Timestamp
    rate_key = unique(order_id, since)

source rates: Rate = sqlite.table("rates")

"""


@pytest.mark.parametrize("name", ["TRUE", "FALSE", "tRUE", "plain"])
def test_an_output_with_the_name_of_a_truth_value_is_read_by_no_other_select(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """SQLite names such a column of a derived table by its place, as `column1`."""
    rows = {(1, 2), (0, 3)}
    for body in (
        "table few:\n    from items\n    select order_id, {0} = qty\n\n"
        "query q:\n    from few\n    select order_id, n = {0}\n",
        "query q:\n    from items\n    select order_id, {0} = qty\n"
        "    qualify row_number() window(partition by order_id order by qty) == 1\n",
        "query q:\n    from items\n    group by order_id\n"
        "    select {0} = order_id, n = sum(qty), r = rank() window(order by order_id)\n",
        "query few:\n    values(order_id: Int, {0}: Int):\n        1, 2\n        0, 3\n\n"
        "query q:\n    from few\n    select order_id, {0}\n",
        # The SQL of these reads the fields of a table through a derived one.
        f"{_RATES}query q:\n    from items\n    asof left join rates on items.order_id =="
        " rates.order_id and items.seen >= rates.since\n"
        "    select items.order_id, v = rates.{0}\n",
        f"{_RATES}query q:\n    intersect all rates, rates\n",
    ):
        sql, reason = _emit(tmp_path, capsys, body.format(name))
        if name != "plain":
            assert not sql and reason == (
                f"SQLite does not keep the column name {name} in a derived table;"
                " select it under another name, here or in a table that this one reads"
            )
            continue
        assert {row[:2] for row in _rows(sql)} == rows
    # Nothing reads the outputs of the last SELECT, nor here that of `few`.
    own = f"    from items\n    select order_id, {name} = qty\n    order by {name}, order_id\n"
    assert set(_rows(_emit(tmp_path, capsys, f"query q:\n{own}")[0])) == rows
    for few in (
        f"query few:\n{own}    limit 9\n",
        f"query few:\n    values(order_id: Int, {name}: Int):\n        1, 2\n        0, 3\n",
    ):
        body = f"{few}\nquery q:\n    from few\n    select order_id\n"
        assert set(_rows(_emit(tmp_path, capsys, body)[0])) == {(1,), (0,)}


def _rows(sql: str, *more: tuple[int, int]) -> list[tuple[Any, ...]]:
    with closing(sqlite3.connect(":memory:")) as database:
        rows = [(1, 2), (0, 3), *more]
        for table, day in (
            ("items (order_id, qty, seen)", 2),
            ("rates (order_id, plain, since)", 1),
        ):
            database.execute(f"CREATE TABLE {table}")
            insert = f"INSERT INTO {table[:5]} VALUES (?, ?, '2024-01-0{day}')"
            database.executemany(insert, rows)
        return database.execute(sql).fetchall()


@pytest.mark.parametrize("name", ["TRUE", "tRUE", "plain"])
def test_the_tests_of_groups_read_no_output_called_true(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """SQLite reads the word `TRUE` as an output so named."""
    body = (
        "query q:\n    from items\n    group by qty\n"
        f"    select qty, n = count(), {name} = 0\n"
        "    having count() > 1 and sum(order_id) * 2 > 1\n"
    )
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    assert sorted(_rows(sql, (5, 2), (6, 4), (7, 6), (8, 6))) == [(2, 2, 0), (6, 2, 0)]


@pytest.mark.parametrize(
    ("body", "marked", "expected"),
    [
        *sqlite.SORTED_GROUPS,
        # A window sorts the groups too. In a project it reads them from a relation of their own.
        (
            f"{sqlite.SORTED_BY_ID}\nquery result:\n    from early\n    group by id\n"
            "    select id, c = count(), n = row_number() window(order by id desc)\n"
            "    order by id\n",
            True,
            [(1, 1, 5), (2, 1, 4), (3, 1, 3), (4, 1, 2), (5, 1, 1)],
        ),
        (
            f"{sqlite.SORTED}    order by amount, id\n    limit 5\n"
            "\nquery result:\n    from early\n    group by amount, id\n"
            "    select amount, id, c = count(), n = row_number()"
            " window(partition by amount order by id desc)\n    order by id\n",
            True,
            [(3, 1, 1, 1), (1, 2, 1, 2), (2, 3, 1, 2), (1, 5, 1, 1), (2, 6, 1, 1)],
        ),
    ],
)
def test_groups_of_a_sorted_cte_come_in_the_order_of_their_reader(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    marked: bool,
    expected: list[tuple[Any, ...]],
) -> None:
    """SQLite 3.53.1 takes the groups in the order of the CTE, whichever way that sorts."""
    path = tmp_path / "sorted.pietto"
    path.write_text(f"{sqlite.HEADER}\n{body}", encoding="utf-8")
    assert cli.main(["emit-sql", str(path), "--dialect=sqlite", "--format=json"]) == 0
    sql = json.loads(capsys.readouterr().out)["artifacts"][-1]["sql"]
    sqlite.judge_sorted_groups(sql, marked, expected)


def _last_sql(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    header: str = sqlite.NULLS_HEADER,
) -> str:
    path = tmp_path / "last.pietto"
    path.write_text(f"{header}\n{body}", encoding="utf-8")
    assert cli.main(["emit-sql", str(path), "--dialect=sqlite", "--format=json"]) == 0
    return json.loads(capsys.readouterr().out)["artifacts"][-1]["sql"]


@pytest.mark.parametrize(("body", "marked", "expected"), sqlite.DISTINCT_NULLS)
def test_a_distinct_in_order_keeps_the_rows_with_none(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    marked: tuple[str, ...],
    expected: list[tuple[Any, ...]],
) -> None:
    """SQLite 3.53.1 jumps from value to value of an index and ends where the NULLs begin."""
    sqlite.judge_distinct(_last_sql(tmp_path, capsys, body), marked, expected)


@pytest.mark.parametrize(
    ("predicate", "rows"),
    [
        ("any(e.id == orders.id for e in orders)", [(2, 10), (3, 20), (3, 30)]),
        (
            "not any(e.id == orders.id and e.id != 3 for e in orders)",
            [(3, 20), (3, 30)],
        ),
    ],
)
def test_a_join_by_a_bounded_values_key_runs_before_a_correlated_test(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    predicate: str,
    rows: list[tuple[int, int]],
) -> None:
    body = f"""\
table wanted:
    values(k: Int, w: Int):
        1, 10
        2, 20
        2, 30

query q:
    from wanted
    inner join orders on wanted.k + 1 == orders.id
    where {predicate}
    select orders.id, w = wanted.w
"""
    sql, reason = _emit(tmp_path, capsys, body)
    assert not reason
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE orders(id INTEGER) STRICT")
        db.executemany("INSERT INTO orders VALUES (?)", ((i,) for i in range(3_000)))
        # Without the join test first, SQLite scans the table for every pair.
        steps = count()
        db.set_progress_handler(lambda: next(steps) > 1_000, 1_000)
        assert sorted(db.execute(sql)) == rows


def test_a_join_by_an_overflowing_values_key_stays_behind_the_filter(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = """\
table wanted:
    values(k: Int):
        1
        9223372036854775807

query q:
    from wanted
    inner join orders on wanted.k + 1 == orders.id
    where not any(e.id == orders.id for e in orders)
    select orders.id
"""
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE orders(id INTEGER) STRICT")
        db.execute("INSERT INTO orders VALUES (1), (2)")
        sql, reason = _emit(tmp_path, capsys, body)
        assert not reason
        assert db.execute(sql).fetchall() == []
        kept, reason = _emit(tmp_path, capsys, body.replace("not any", "any"))
        assert not reason
        with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
            db.execute(kept).fetchall()


def test_a_join_finds_the_values_of_a_distinct_with_a_limit_by_an_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite knows no type of a value behind a `+`, and builds no index over one."""
    body = """query few:
    from orders
    select distinct amount
    order by amount
    limit 1000

query result:
    from orders
    left join few on few.amount == orders.id
    select id = orders.id, amount = few.amount
"""
    sql = _last_sql(tmp_path, capsys, body)
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.execute("CREATE TABLE orders (id INTEGER, amount INTEGER)")
        plan = connection.execute(f"EXPLAIN QUERY PLAN {sql}").fetchall()
    assert any("AUTOMATIC" in step[3] for step in plan), plan


@pytest.mark.parametrize(("body", "filled", "expected"), sqlite.LISTED_JOINS)
def test_an_outer_join_with_a_list_matches_no_none(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    filled: int,
    expected: list[tuple[Any, ...]],
) -> None:
    """SQLite 3.53.1 goes on with the list after the row of an order that wants `None`."""
    sql = _last_sql(tmp_path, capsys, body, sqlite.WANTED_HEADER)
    sqlite.judge_listed(sql, filled, expected)


@pytest.mark.parametrize(("kind", "case"), (("Text", 0), ("Bytes", 0), ("Text", -1)))
def test_an_outer_join_with_a_list_matches_an_empty_value_alone(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str, case: int
) -> None:
    """The value that stands for a `None` equals no value of the type."""
    body, filled, expected = sqlite.LISTED_JOINS[case]
    body = body.replace("wanted = 9", 'wanted = "z"')
    header = sqlite.WANTED_HEADER.replace("Int | None", f"{kind} | None")
    sql = _last_sql(tmp_path, capsys, body, header)
    sqlite.judge_listed(sql, filled, expected, kind)


@pytest.mark.parametrize("kind", ("right", "full"))
def test_a_constant_of_a_table_behind_an_or_of_a_file_leaves_a_join_its_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    body = sqlite.CONSTANT_OUTPUT.replace("{kind}", kind)
    sqlite.judge_constant_output(
        _last_sql(tmp_path, capsys, body, sqlite.WANTED_HEADER)
    )


@pytest.mark.parametrize("kind", ("right", "full"))
@pytest.mark.parametrize("form", sqlite.FORGETFUL)
def test_a_right_or_full_join_behind_an_or_of_a_file_knows_its_partners(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], form: str, kind: str
) -> None:
    """SQLite copies such a test into each branch of the `or`, where it leaves out the partners."""
    body, expected = sqlite.FORGETFUL[form]
    sql = _last_sql(
        tmp_path, capsys, body.replace("{kind}", kind), sqlite.WANTED_HEADER
    )
    needed = (form, kind) != ("or with a field that is never None", "full")
    sqlite.judge_forgetful(sql, expected, needed)


@pytest.mark.parametrize("case", sqlite.CALLED)
def test_an_index_on_a_call_over_the_column_of_a_constant_loses_no_row(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], case: str
) -> None:
    """SQLite 3.53.2 writes the constant into the call, and reads that from the index too early."""
    expression, body = sqlite.CALLED[case]
    sql = _last_sql(tmp_path, capsys, body, sqlite.CALLED_HEADER)
    sqlite.judge_called(sql, expression)


@pytest.mark.parametrize("case", sqlite.CARRIED)
def test_a_constant_beside_plain_tests_alone_keeps_its_plain_form(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], case: str
) -> None:
    sql = _last_sql(tmp_path, capsys, sqlite.CARRIED[case], sqlite.CALLED_HEADER)
    assert not sqlite.holds_apart(sql), sql


@pytest.mark.parametrize("case", sqlite.APART)
def test_a_constant_beside_any_calculation_with_its_column_stands_apart(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], case: str
) -> None:
    sql = _last_sql(tmp_path, capsys, sqlite.APART[case], sqlite.CALLED_HEADER)
    assert sqlite.holds_apart(sql), sql


def test_a_constant_beside_a_joined_column_still_finds_the_rows_of_both(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = sqlite.CARRIED["a join by the column"]
    sqlite.judge_carried(_last_sql(tmp_path, capsys, body, sqlite.CALLED_HEADER))


def test_a_text_beside_a_call_keeps_the_collation_of_its_column(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A file compares by that, and finds the rows by an index of it."""
    _, body = sqlite.CALLED["a join"]
    sql = _last_sql(tmp_path, capsys, body, sqlite.CALLED_HEADER)
    assert "= CAST('X' AS TEXT)" in sql and "COLLATE" not in sql, sql


def test_a_constant_that_can_fail_waits_for_an_any_beside_a_call(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite runs an `EXISTS` after the tests without a subquery."""
    body = """\
query result:
    from guests
    cross join staff
    where not any(m.id == staff.id for m in members)\
 and staff.age == 9223372036854775807 + 1 and sign(staff.age) == guests.points
    select a = guests.id, b = staff.id
"""
    sql = _last_sql(tmp_path, capsys, body, sqlite.CALLED_HEADER)
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.add_people(connection)
        assert connection.execute(sql).fetchall() == []


_OF_PROD = "inner join prod on prod.id == sales.prod"
_OF_TOTALS = "inner join totals on totals.cust == sales.cust"
_OF_LATEST = "inner join latest on latest.cust == sales.cust"
_IDS = "select a = sales.id, b = totals.last"
_FOUND = "inner join joined on joined.cust == latest.cust"
_OUTER = "inner join joined on same_value(joined.cat, latest.prod)"
_WITH_PROD = ("from sales", "left join prod on prod.id == sales.prod")


@pytest.mark.parametrize(
    ("result", "joined", "written"),
    [
        # SQLite would pair the few rows with `prod` before it reads the sales that tie them.
        (
            ("from sales", _OF_PROD, _OF_LATEST, "select a = sales.id, b = latest.id"),
            (),
            "CROSS JOIN `latest`",
        ),
        (
            (
                "from sales",
                _OF_PROD,
                "inner join ranked on ranked.cust == sales.cust",
                "where ranked.pos == 1",
                "select a = sales.id, b = ranked.id",
            ),
            (),
            "CROSS JOIN `ranked`",
        ),
        (
            (
                "from sales",
                _OF_PROD,
                "left join flagged on flagged.cust == sales.cust",
                "where flagged.newest",
                "select a = sales.id, b = flagged.id",
            ),
            (),
            "CROSS JOIN `flagged`",
        ),
        (
            (
                "from latest",
                "inner join joined on joined.cust == latest.cust",
                "select a = joined.id, b = latest.id",
            ),
            ("from sales", _OF_PROD, "select sales.id, sales.cust, prod.cat"),
            "CROSS JOIN `prod`",
        ),
        # A match by the second table must preserve the authored FROM and all ON terms.
        (
            ("from latest", _FOUND, "select a = joined.id, b = latest.id"),
            (
                "from prod",
                "inner join sales on sales.prod == prod.id",
                "select sales.id, sales.cust, prod.cat",
            ),
            "FROM `prod` AS `prod` INNER JOIN `sales` AS `sales` ON `sales`.`prod` = `prod`.`id`",
        ),
        (
            ("from latest", _OUTER, "select a = joined.id, b = latest.id"),
            (*_WITH_PROD, "select sales.id, cat = prod.id"),
            "`joined` AS MATERIALIZED",
        ),
        # For the order of a unique field SQLite would take the product of the inputs.
        (
            ("from sales", _OF_TOTALS, _IDS, "order by a, b"),
            (),
            "ORDER BY +`sales`.`id` ASC NULLS LAST, `totals`.`last` ASC",
        ),
        (
            ("from sales", _OF_PROD, _OF_TOTALS, _IDS, "order by a desc, b"),
            (),
            "ORDER BY +`sales`.`id` DESC",
        ),
        (
            ("from joined", "select a, b", "order by a, b"),
            ("from sales", _OF_TOTALS, _IDS),
            "ORDER BY +`joined`.`a` ASC",
        ),
        (
            (
                "from sales",
                _OF_TOTALS,
                "group by totals.last, sales.id, sales.code",
                f"{_IDS}, n = count()",
            ),
            (),
            "GROUP BY `totals`.`last`, +`sales`.`id`, +`sales`.`code`",
        ),
        (
            (
                "from sales",
                _OF_TOTALS,
                f"{_IDS}, n = row_number() window(order by sales.id, totals.last)",
            ),
            (),
            "OVER (ORDER BY +`sales`.`id` ASC",
        ),
        # The sales drive both lookups, so SQLite can stop in the order of their key.
        (
            ("from sales", _OF_PROD, _OF_TOTALS, _IDS, "order by a, b", "limit 10"),
            (),
            "ORDER BY `sales`.`id` ASC NULLS LAST, `totals`.`last` ASC NULLS LAST LIMIT 10 + 0",
        ),
        # The groups can drive this lookup. Keep the + for sparse matches.
        (
            ("from sales", _OF_TOTALS, _IDS, "order by a, b", "limit 1000"),
            (),
            "ORDER BY +`sales`.`id` ASC NULLS LAST, `totals`.`last` ASC NULLS LAST LIMIT 1000",
        ),
    ],
)
def test_a_file_reads_no_product_of_its_inputs(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    result: tuple[str, ...],
    joined: tuple[str, ...],
    written: str,
) -> None:
    """The work grows as the rows do, with statistics and without, with indexes and without."""
    sql = _shop_sql(tmp_path, capsys, result, joined)
    assert written in sql
    sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize(
    ("result", "joined"),
    [
        # A small `limit` where the field is not unique or a row finds several of another table,
        # one key, the key of the few rows first, and no input of few rows.
        (("from sales", _OF_TOTALS, "select a = sales.cust, b = totals.last"), ()),
        (
            (
                "from sales",
                "inner join refunds on refunds.cust == sales.cust",
                _OF_TOTALS,
                _IDS,
            ),
            (),
        ),
        (("from sales", _OF_TOTALS, "select a = totals.last, b = sales.id"), ()),
        (("from sales", _OF_PROD, "select a = sales.id, b = prod.cat"), ()),
    ],
)
def test_a_file_keeps_an_order_that_sqlite_can_use(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    result: tuple[str, ...],
    joined: tuple[str, ...],
) -> None:
    page = (*result, "order by a, b", "limit 10")
    assert "+`" not in _shop_sql(tmp_path, capsys, page, joined)


@pytest.mark.parametrize(
    ("body", "rows", "expected"),
    [
        # Two sales with one id: the second sort column decides, with one lookup or with two.
        (
            """query result:
    from sales
    inner join totals on totals.cust == sales.cust
    select sales.id, totals.last
    order by sales.id, totals.last
    limit 1
""",
            "INSERT INTO sales VALUES (77, 1, 1), (77, 2, 1);",
            [(77, 10)],
        ),
        (
            """query result:
    from sales
    inner join prod on prod.id == sales.prod
    inner join totals on totals.cust == sales.cust
    select sales.id, totals.last
    order by sales.id desc, totals.last
    limit 1
""",
            "INSERT INTO sales VALUES (77, 1, 1), (77, 2, 1);",
            [(77, 10)],
        ),
        # The same, where no other table decides the order.
        (
            """query result:
    from sales
    inner join prod on prod.id == sales.prod
    inner join totals on totals.cust == sales.cust
    select sales.id, sales.prod, sales.cust, totals.last
    order by sales.id, sales.prod, sales.cust desc
    limit 1
""",
            "INSERT INTO sales VALUES (77, 1, 1), (77, 2, 1);",
            [(77, 1, 2, 10)],
        ),
        # Two products with one id.
        (
            """query result:
    from sales
    inner join prod on prod.id == sales.prod
    inner join totals on totals.cust == sales.cust
    select sales.id, prod.cat, totals.last
    order by sales.id, prod.cat desc
    limit 1
""",
            "INSERT INTO sales VALUES (77, 1, 1); INSERT INTO prod VALUES (1, 9);",
            [(77, 9, 21)],
        ),
        # Two refunds with one id make one group.
        (
            """query pairs:
    from prod
    left join sales on sales.prod == prod.id
    select sales.id, sales.cust

query largest:
    from refunds
    group by id
    select id, most = max(sale)

query result:
    from pairs
    inner join largest on largest.id == pairs.cust
    select pairs.id, largest.most
""",
            "INSERT INTO sales VALUES (77, 1, 1); INSERT INTO refunds VALUES (1, 80, 5);",
            [(77, 80)],
        ),
        # Two sales with the id that the query asks for have two customers.
        (
            """query counts:
    from refunds
    group by cust
    select cust, n = count()

query result:
    from sales
    inner join prod on prod.id == sales.prod
    inner join counts on counts.cust == sales.cust
    where sales.id == 77
    select sales.cust, counts.n
""",
            "INSERT INTO sales VALUES (77, 2, 1), (77, 1, 1);"
            "INSERT INTO refunds VALUES (3, 4, 1);",
            [(1, 2), (2, 1)],
        ),
    ],
    ids=[
        "page",
        "page of two lookups",
        "page of its own fields",
        "page of a table",
        "extremum",
        "count",
    ],
)
def test_no_row_of_a_file_depends_on_a_declared_key(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    body: str,
    rows: str,
    expected: list[tuple[int, ...]],
) -> None:
    """Each shape declares `unique(id)`, and here a table breaks it."""
    totals = "query totals:\n    from refunds\n    group by cust\n    select cust, last = max(sale)\n\n"
    sql = _last_sql(tmp_path, capsys, totals + body, sqlite.SHOP_HEADER)
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript(f"""
            CREATE TABLE sales(id INTEGER, cust INTEGER, prod INTEGER);
            CREATE TABLE prod(id INTEGER, cat INTEGER);
            CREATE TABLE refunds(id INTEGER, sale INTEGER, cust INTEGER);
            INSERT INTO prod VALUES (1, 5);
            INSERT INTO refunds VALUES (1, 21, 1), (2, 10, 2);
            {rows}
        """)
        assert sorted(db.execute(sql)) == expected
        db.executescript("CREATE INDEX by_id ON sales(id); ANALYZE;")
        assert sorted(db.execute(sql)) == expected


@pytest.mark.parametrize(
    "indexes",
    [(), ("UNIQUE INDEX", "sales", "prod"), ("INDEX", "sales")],
    ids=["primary keys", "unique indexes", "a plain index"],
)
@pytest.mark.parametrize(
    ("clauses", "row", "limit"),
    [
        ((_IDS, "order by a desc, b", "limit 7"), True, "7 + 0"),
        (
            (f"{_IDS}, c = prod.cat", "order by a desc, c, b", "limit 7"),
            True,
            "7 + 0",
        ),
        (
            ("where sales.cust > 5", _IDS, "order by a, b", "limit 1"),
            True,
            "1 + 0",
        ),
        # The sales alone decide the order.
        ((f"{_IDS}, c = sales.cust", "order by a, c", "limit 7"), False, "7"),
        (
            (f"{_IDS}, c = sales.cust, d = sales.prod", "order by a, c, d", "limit 7"),
            False,
            "7 + 0",
        ),
    ],
    ids=["two", "three", "the first row of a range", "two own", "three own"],
)
def test_a_page_by_a_key_sorts_only_the_rows_that_share_it(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    clauses: tuple[str, ...],
    row: bool,
    limit: str,
    indexes: tuple[str, ...],
) -> None:
    """SQLite reads as many sales as the page needs, also where it has to index the products."""
    page = ("from sales", _OF_PROD, _OF_TOTALS, *clauses)
    whole, written = _shop_sql(tmp_path, capsys, page, ()).rsplit(" LIMIT ", 1)
    assert ("CROSS JOIN (SELECT 1) CROSS JOIN `prod`" in whole) == row
    assert written == limit
    with closing(sqlite3.connect(":memory:")) as db:
        sqlite.shop(db, 6000, key=not indexes, indexed=True)
        for name in indexes[1:]:
            db.execute(f"CREATE {indexes[0]} i_{name}_id ON {name} (id)")
        sql = f"{whole} LIMIT {written}"
        plan = [step[3] for step in db.execute(f"EXPLAIN QUERY PLAN {sql}")]
        assert "USE TEMP B-TREE FOR ORDER BY" not in plan, plan
        runs = []
        for text in (sql, whole):
            ticks = count()
            db.set_progress_handler(lambda ticks=ticks: next(ticks) < 0, 100)
            runs.append((db.execute(text).fetchall(), next(ticks)))
        (found, few), (every, all_) = runs
        assert found == every[: int(limit[0])] and 3 * few < all_, (few, all_)


def test_a_file_keeps_the_full_order_of_several_groups_per_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    sql = _shop_sql(
        tmp_path, capsys, sqlite.CUSTOMER_PAGE, sqlite.GROUPS_BY_CUSTOMER_AND_CODE
    )
    sqlite.check_customer_page(sql)


@pytest.mark.parametrize(
    ("first", "header"),
    [
        ("sales.cust", sqlite.SHOP_HEADER),
        ("sales.id", sqlite.SHOP_HEADER.replace("id: Int", "id: Int | None", 1)),
        ("sales.id", sqlite.SHOP_HEADER.replace("unique(id)", "unique(id, prod)", 1)),
    ],
)
def test_a_file_keeps_ties_of_a_page_without_a_non_null_single_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], first: str, header: str
) -> None:
    page = (
        "from sales",
        _OF_TOTALS,
        _IDS.replace("sales.id", first),
        "order by a, b desc",
        "limit 7",
    )
    totals = "query totals:\n    from refunds\n    group by cust\n    select cust, last = max(sale)\n\n"
    sql = " ".join(
        _last_sql(tmp_path, capsys, totals + sqlite.shop_body(page, ()), header).split()
    )
    assert ", `totals`.`last` DESC" in sql.rsplit("ORDER BY", 1)[1]


@pytest.mark.parametrize(
    ("join", "value", "limit"),
    [
        (_OF_TOTALS.replace("inner", "left"), "totals.last", 7),
        (_OF_TOTALS, "totals.last + sales.prod", 7),
        (_OF_TOTALS, "totals.last", 1001),
        ("inner join refunds on refunds.cust == sales.cust", "refunds.sale", 7),
    ],
)
def test_a_file_keeps_the_full_order_outside_a_small_page_of_plain_lookups(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    join: str,
    value: str,
    limit: int,
) -> None:
    page = (
        "from sales",
        join,
        _IDS.replace("totals.last", value),
        "order by a, b",
        f"limit {limit}",
    )
    assert (
        "NULLS LAST," in _shop_sql(tmp_path, capsys, page, ()).rsplit("ORDER BY", 1)[1]
    )


@pytest.mark.parametrize(
    ("value", "test"),
    [("sales.id", ("where joined.v == 77",)), ("sales.id * sales.prod", ())],
)
def test_a_file_stores_no_relation_whose_rows_a_reader_picks(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    value: str,
    test: tuple[str, ...],
) -> None:
    """The test finds the rows in the relation, and no check runs for a row that it leaves out."""
    result = ("from latest", _OUTER, *test, "select a = joined.v, b = latest.id")
    joined = (*_WITH_PROD, f"select cat = prod.id, v = {value}")
    assert "`joined` AS (" in _shop_sql(tmp_path, capsys, result, joined)


@pytest.mark.parametrize(
    "match", ["same_value(joined.cat, totals.cust)", "joined.cat == totals.cust"]
)
def test_a_file_indexes_a_later_join_key_before_a_checked_output(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], match: str
) -> None:
    """Store the fields of the LEFT JOIN. Only a row that matched the groups needs its product."""
    result = (
        "from totals",
        f"inner join joined on {match}",
        "select joined.id, joined.v",
    )
    joined = (*_WITH_PROD, "select sales.id, prod.cat, v = sales.cust * 3")
    sql = _shop_sql(tmp_path, capsys, result, joined)
    sqlite.grows_as_the_rows(sql)
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript("""
            CREATE TABLE sales(id INTEGER PRIMARY KEY, cust INTEGER, prod INTEGER, code TEXT);
            CREATE TABLE prod(id INTEGER PRIMARY KEY, cat INTEGER, code TEXT);
            CREATE TABLE refunds(id INTEGER PRIMARY KEY, sale INTEGER, cust INTEGER, code TEXT);
            INSERT INTO sales VALUES (1, 2, 10, ''), (2, 1 << 62, 20, ''), (3, 1 << 62, 30, '');
            INSERT INTO prod VALUES (10, 7, ''), (20, 8, '');
            INSERT INTO refunds VALUES (4, 1, 7, '');
        """)
        assert connection.execute(sql).fetchall() == [(1, 6)]
        connection.execute("INSERT INTO refunds VALUES (5, 2, 8, '')")
        with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
            connection.execute(sql).fetchall()


@pytest.mark.parametrize("group_first", [False, True])
@pytest.mark.parametrize("join", ["inner", "left"])
def test_a_join_through_both_keys_exposes_only_the_authored_outputs(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    group_first: bool,
    join: str,
) -> None:
    first, second = ("totals", "joined") if group_first else ("joined", "totals")
    match = "totals.cust == joined.p" if group_first else "joined.p == totals.cust"
    result = (
        f"from {first}",
        f"inner join {second} on {match}",
        "select joined.id, joined.v, joined.__PIETTO_KEY_0, totals.last",
    )
    joined = (
        "from prod",
        f"{join} join sales on sales.prod == prod.id",
        "select sales.id, p = sales.prod, v = sales.cust * 3, __PIETTO_KEY_0 = prod.cat",
    )
    sql = _shop_sql(tmp_path, capsys, result, joined)
    assert "`prod`.`id` AS `__pietto_key_1`" in sql
    assert "AND `totals`.`cust` = `joined`.`__pietto_key_1`" in sql
    assert "`joined`.`p`" in sql
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript("""
            CREATE TABLE prod(id INTEGER PRIMARY KEY, cat INTEGER);
            CREATE TABLE sales(id INTEGER PRIMARY KEY, prod INTEGER, cust INTEGER);
            CREATE TABLE refunds(id INTEGER PRIMARY KEY, cust INTEGER, sale INTEGER);
            INSERT INTO prod VALUES (2, 1), (3, 0), (4, 7);
            INSERT INTO sales VALUES (5, 2, 8), (6, 2, 9), (7, 3, 1 << 62);
            INSERT INTO refunds VALUES (8, 2, 4), (9, 2, 5), (10, 4, 6);
        """)
        assert sorted(connection.execute(sql)) == [(5, 24, 1, 5), (6, 27, 1, 5)]
        connection.execute("INSERT INTO refunds VALUES (11, 3, 7)")
        with pytest.raises(sqlite3.OperationalError, match="integer overflow"):
            connection.execute(sql).fetchall()


@pytest.mark.parametrize(
    "match",
    [
        "totals.cust == joined.other",
        "same_value(totals.cust, joined.p)",
        "totals.cust == joined.p + 1",
    ],
)
def test_a_join_through_both_keys_needs_the_same_plain_equality(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], match: str
) -> None:
    joined = (
        "from prod",
        "left join sales on sales.prod == prod.id",
        "select sales.id, p = sales.prod, other = sales.cust",
    )
    result = (
        "from totals",
        f"inner join joined on {match}",
        "select joined.id, totals.last",
    )
    assert "__pietto_key" not in _shop_sql(tmp_path, capsys, result, joined)


def test_an_indexed_page_starts_with_the_ordered_table(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A window test inside the lookup does not force the page to sort all the sales."""
    result = (
        "from sales",
        _OF_LATEST,
        _OF_PROD,
        "select a = sales.cust, b = latest.id, c = sales.id",
        "order by a, b, c",
        "limit 7",
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    assert "CROSS JOIN `latest`" in sql
    assert "ORDER BY `sales`.`cust` ASC" in sql
    sqlite.grows_as_the_rows(sql)


_SOLD_PRODUCTS = ("from sales", _OF_PROD, "select p = prod.id, sales.id, sales.cust")


def test_a_group_and_a_lookup_can_group_by_the_key_of_the_sale(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Each sale finds one product. The product alone can find many sales."""
    joined = _SOLD_PRODUCTS
    result = (
        "from joined",
        "inner join latest on joined.cust == latest.cust",
        "group by joined.p, joined.id",
        "select joined.p, joined.id, n = count()",
    )
    sql = _shop_sql(tmp_path, capsys, result, joined)
    assert "GROUP BY +`joined`.`p`, `joined`.`id`" in sql
    assert "MAX(`sales`.`id`)" in sql and "ROW_NUMBER()" not in sql
    sqlite.grows_as_the_rows(sql)
    # With the windowed input first, group the matching sales by id
    # before the product. Both keys and every row must survive.
    reverse = (
        "from latest",
        "inner join joined on joined.cust == latest.cust",
        *result[2:],
    )
    other = _shop_sql(tmp_path, capsys, reverse, joined)
    assert "GROUP BY `joined`.`id`, `joined`.`p`" in other
    assert "ROW_NUMBER()" in other
    with closing(sqlite3.connect(":memory:")) as db:
        sqlite.shop(db, 1000, key=True, indexed=True)
        assert (
            sorted(db.execute(other))
            == sorted(db.execute(sql))
            == sorted((i * 11 % 20, i, 1) for i in range(1000))
        )
    sqlite.grows_as_the_rows(other)


_TWO_LOOKUPS = (
    "from sales",
    _OF_PROD,
    "inner join refunds on sales.cust == refunds.id",
    "select p = prod.id, sales.id, cust = refunds.id",
)


def test_a_small_ranking_table_keeps_an_index_on_the_other_lookup(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """A shared shape can describe very different numbers of rows."""
    header = sqlite.SHOP_HEADER + 'source history: Of_sales = sqlite.table("history")\n'
    queries = sqlite.SHOP_QUERIES.replace("from sales", "from history", 1)
    result = (
        "from joined",
        "inner join latest on latest.cust == joined.cust",
        "select joined.p, joined.id",
        "order by joined.p, joined.id",
    )
    sql = _shop_sql(
        tmp_path, capsys, result, _TWO_LOOKUPS, header=header, queries=queries
    )
    grouped = (
        *result[:2],
        "group by joined.p, latest.prod",
        "select joined.p, latest.prod, n = count()",
    )
    groups = _shop_sql(
        tmp_path, capsys, grouped, _TWO_LOOKUPS, header=header, queries=queries
    )
    assert "ROW_NUMBER()" in sql and "ROW_NUMBER()" in groups
    with closing(sqlite3.connect(":memory:")) as db:
        size = 1500
        sqlite.shop(db, size, key=False, indexed=False)
        db.executescript("""
            CREATE TABLE history (id INTEGER, cust INTEGER, prod INTEGER, code TEXT) STRICT;
            INSERT INTO history VALUES (42, -1, 71, 'x');
            DELETE FROM prod WHERE id >= 15;
            DELETE FROM refunds WHERE id >= 75;
            UPDATE sales SET cust = cust % 75, prod = prod % 15;
            ANALYZE;
        """)
        # Grouping the one history row caused SQLite to scan all refunds
        # for each sale. Keep enough headroom to build an automatic index.
        if sqlite.observe(db) == sqlite.QUALIFIED_SQLITE_BUILD:
            db.set_progress_handler(lambda: 1, 200 * size)
        assert db.execute(sql).fetchall() == []
        db.execute("UPDATE history SET cust = 1")
        assert db.execute(sql).fetchall() == sorted(
            (i * 11 % 15, i) for i in range(size) if i * 7 % 75 == 1
        )
        assert db.execute(groups).fetchall() == [(8, 71, 20)]


def test_an_unread_left_group_keeps_the_column_read_and_each_sale(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    result = (
        "from sales",
        "left join totals on totals.cust == sales.cust",
        "select sales.id",
        "order by sales.id",
    )
    header = sqlite.SHOP_HEADER.replace("cust: Int", "cust: Int | None")
    sql = _shop_sql(tmp_path, capsys, result, (), header=header)
    assert "FROM `refunds` WHERE 0 GROUP BY `refunds`.`cust`" in sql

    def deny_group(
        action: int, table: str | None, column: str | None, *_: object
    ) -> int:
        if action == sqlite3.SQLITE_READ and (table, column) == ("refunds", "cust"):
            return sqlite3.SQLITE_DENY
        return sqlite3.SQLITE_OK

    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales (id INTEGER, cust INTEGER) STRICT;
            CREATE TABLE refunds (cust INTEGER, false INTEGER) STRICT;
            INSERT INTO sales VALUES (1, 2), (2, 2), (3, 4), (4, NULL);
        """)
        expected = [(1,), (2,), (3,), (4,)]
        assert db.execute(sql).fetchall() == expected
        db.execute("INSERT INTO refunds VALUES (2, 1), (2, 1), (NULL, 1)")
        assert db.execute(sql).fetchall() == expected
        db.set_authorizer(deny_group)
        with pytest.raises(sqlite3.DatabaseError, match="refunds.cust"):
            db.execute(sql)


def test_a_left_group_can_still_set_order_multiply_rows_or_fail(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    result = (
        "from sales",
        "left join totals on totals.cust == sales.cust",
        "select sales.id",
    )
    ordered = _shop_sql(
        tmp_path, capsys, (*result, "order by totals.cust, sales.id"), ()
    )
    totals = "query totals:\n    from refunds\n    group by cust\n    select cust, n = count()\n"
    multiple = _shop_sql(
        tmp_path,
        capsys,
        result,
        (),
        queries=totals.replace("group by cust", "group by cust, sale"),
    )
    checked = _shop_sql(
        tmp_path,
        capsys,
        result,
        (),
        queries=totals.replace(
            "group by cust", "where 7 / sale > 0\n    group by cust"
        ),
    )
    shared = _shop_sql(
        tmp_path,
        capsys,
        tuple(line.replace("sales", "joined") for line in result),
        ("from sales", _OF_TOTALS, "select sales.id, sales.cust"),
    )
    assert all("WHERE 0" not in sql for sql in (ordered, multiple, checked, shared))
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales (id INTEGER, cust INTEGER) STRICT;
            CREATE TABLE refunds (cust INTEGER, sale INTEGER) STRICT;
            INSERT INTO sales VALUES (1, 7), (2, 2), (3, 4);
            INSERT INTO refunds VALUES (2, 0), (2, 1), (4, 2);
        """)
        assert db.execute(ordered).fetchall() == [(2,), (3,), (1,)]
        assert sorted(db.execute(multiple)) == [(1,), (2,), (2,), (3,)]
        assert sorted(db.execute(shared)) == [(2,), (3,)]
        with pytest.raises(sqlite3.OperationalError, match="Int division by zero"):
            db.execute(checked).fetchall()


@pytest.mark.parametrize(
    ("kind", "direction", "pick", "products"),
    [
        ("inner", "desc", "MAX", (3, 3, 7)),
        ("left", "asc", "MIN", (8, 8, 11)),
    ],
)
def test_a_lookup_reads_other_fields_of_the_first_sale(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    kind: str,
    direction: str,
    pick: str,
    products: tuple[int, ...],
) -> None:
    result = (
        "from joined",
        f"{kind} join ranked on ranked.cust == joined.cust",
        "where 1 == ranked.pos",
        "select joined.id, item = ranked.prod, n = ranked.pos",
        "order by joined.id",
    )
    header = sqlite.SHOP_HEADER.replace(
        "    k = unique(id)",
        "    stamp: Int\n    k = unique(id)\n    seq = unique(stamp)",
        1,
    )
    ranked = sqlite.SHOP_QUERIES.replace(
        "order by id desc", f"order by stamp {direction}", 1
    )
    sql = _shop_sql(
        tmp_path, capsys, result, _SOLD_PRODUCTS, header=header, queries=ranked
    )
    assert "CROSS JOIN `ranked`" in sql and "ROW_NUMBER()" not in sql
    assert f"{pick}(`sales`.`stamp`)" in sql and "GROUP BY `sales`.`cust`" in sql

    def deny_stamp(
        action: int, table: str | None, column: str | None, *_: object
    ) -> int:
        if action == sqlite3.SQLITE_READ and (table, column) == ("sales", "stamp"):
            return sqlite3.SQLITE_DENY
        return sqlite3.SQLITE_OK

    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales (id INTEGER, cust INTEGER, prod INTEGER, stamp INTEGER) STRICT;
            CREATE TABLE prod (id INTEGER) STRICT;
            INSERT INTO prod VALUES (1);
        """)
        assert db.execute(sql).fetchall() == []
        db.executescript("""
            INSERT INTO sales VALUES (1, 1, 1, 7), (2, 1, 1, 8), (3, 2, 1, -2),
                (4, 3, 3, 3), (5, 1, 8, -9223372036854775808),
                (6, 1, 3, 9223372036854775807), (7, 2, 7, 0), (8, 2, 11, -4);
        """)
        expected = [(i, product, 1) for i, product in enumerate(products, 1)]
        assert db.execute(sql).fetchall() == expected
        db.executescript("CREATE INDEX by_sale ON sales(cust, stamp DESC); ANALYZE;")
        assert db.execute(sql).fetchall() == expected
        # A customer whose only sale has no stamp, which the shape rules out.
        db.execute("INSERT INTO sales VALUES (9, 4, 1, NULL)")
        assert db.execute(sql).fetchall() == [*expected, (9, 1, 1)]
        # Only the window order needs this column.
        db.set_authorizer(deny_stamp)
        with pytest.raises(sqlite3.DatabaseError, match="sales.stamp"):
            db.execute(sql)


@pytest.mark.parametrize(
    ("predicate", "order", "item"),
    [
        ("ranked.pos == 2", "id desc", "ranked.prod"),
        ("ranked.pos == 1 or joined.id == 0", "id desc", "ranked.prod"),
        ("ranked.pos == 1", "prod, id", "ranked.prod"),
        ("ranked.pos == 1", "id desc nulls first", "ranked.prod"),
        ("ranked.pos == 1", "id desc", "7 / ranked.prod"),
    ],
)
def test_a_lookup_keeps_the_window_for_other_rows_keys_or_checks(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    predicate: str,
    order: str,
    item: str,
) -> None:
    result = (
        "from joined",
        "inner join ranked on ranked.cust == joined.cust",
        f"where {predicate}",
        f"select joined.id, item = {item}",
    )
    ranked = sqlite.SHOP_QUERIES.replace("order by id desc", f"order by {order}", 1)
    sql = _shop_sql(tmp_path, capsys, result, _SOLD_PRODUCTS, queries=ranked)
    assert "ROW_NUMBER()" in sql
    if "/" in item:
        with closing(sqlite3.connect(":memory:")) as db:
            sqlite.shop(db, 100, key=True, indexed=True)
            with pytest.raises(sqlite3.OperationalError, match="Int division by zero"):
                db.execute(sql).fetchall()


@pytest.mark.parametrize(
    "header",
    [
        sqlite.SHOP_HEADER.replace("k = unique(id)", "k = unique(cust, id)", 1),
        sqlite.SHOP_HEADER.replace("cust: Int", "cust: Int | None", 1),
    ],
)
def test_a_lookup_requires_a_non_null_partition_and_a_single_order_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], header: str
) -> None:
    result = (
        "from joined",
        "inner join ranked on ranked.cust == joined.cust",
        "where ranked.pos == 1",
        "select joined.id, item = ranked.prod",
    )
    sql = _shop_sql(tmp_path, capsys, result, _SOLD_PRODUCTS, header=header)
    assert "ROW_NUMBER()" in sql


def test_a_second_reader_still_sees_later_ranks(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    joined = (
        "from ranked",
        "inner join prod on prod.id == ranked.prod",
        "select ranked.id, ranked.cust",
    )
    result = (
        "from joined",
        "inner join ranked on ranked.cust == joined.cust",
        "where ranked.pos == 1",
        "select joined.id, newest = ranked.id",
    )
    sql = _shop_sql(tmp_path, capsys, result, joined)
    assert "ROW_NUMBER()" in sql
    with closing(sqlite3.connect(":memory:")) as db:
        sqlite.shop(db, 100, key=True, indexed=False)
        assert sorted(db.execute(sql)) == [(i, 80 + i % 20) for i in range(100)]


@pytest.mark.parametrize("join", ["inner", "left"])
def test_a_sort_by_a_lookup_and_its_sale_starts_with_the_sales(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], join: str
) -> None:
    result = (
        "from joined",
        f"{join} join totals on totals.cust == joined.cust",
        "select joined.p, joined.id",
        "order by joined.p, joined.id",
    )
    sql = _shop_sql(tmp_path, capsys, result, _TWO_LOOKUPS)
    assert "CROSS JOIN `prod`" in sql and "CROSS JOIN `refunds`" in sql
    assert "ORDER BY +`joined`.`p`" in sql
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 6000, key=True, indexed=True)
        connection.execute("ANALYZE")
        plan = [step[3] for step in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
        assert any("SCAN sales" in step for step in plan), plan
        rows = connection.execute(sql).fetchall()
        # The refunds cover every fifth customer. A left join keeps the others.
        assert rows == sorted(
            (i * 11 % 120, i) for i in range(6000) if join == "left" or i % 5 == 0
        )
    sqlite.grows_as_the_rows(sql)


def test_an_order_by_the_sale_and_the_group_still_sorts_the_matches(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    result = (
        "from joined",
        "left join totals on totals.cust == joined.cust",
        "select joined.id, totals.last",
        "order by joined.id, totals.last",
    )
    sql = _shop_sql(tmp_path, capsys, result, _TWO_LOOKUPS)
    assert "ORDER BY +`joined`.`id`" in sql
    assert "CROSS JOIN" not in sql
    sqlite.grows_as_the_rows(sql)


def test_a_group_and_a_lookup_do_not_pair_every_product_with_every_sale(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Without an index on the foreign key SQLite can scan all sales for each product."""
    joined = ("from sales", _OF_PROD, "select p = prod.id, sales.id, sales.cust")
    result = (
        "from joined",
        "inner join latest on joined.cust == latest.cust",
        "select joined.p, joined.id",
        "order by joined.p, joined.id",
    )
    sql = _shop_sql(tmp_path, capsys, result, joined)
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 6000, key=True, indexed=False)
        connection.execute("ANALYZE")
        plan = [step[3] for step in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
        assert any("SEARCH prod USING INTEGER PRIMARY KEY" in step for step in plan), (
            plan
        )
    sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize(
    ("first", "filters", "page"),
    [
        (_OF_PROD, (), True),
        (_OF_PROD, ("where sales.id > 0",), False),
        ("left join prod on prod.id == sales.prod", (), False),
        ("inner join prod on same_value(prod.id, sales.prod)", (), False),
        ("inner join prod on prod.id == sales.prod + 1", (), False),
    ],
)
def test_an_indexed_page_sorts_only_within_each_lookup_key(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    first: str,
    filters: tuple[str, ...],
    page: bool,
) -> None:
    result = (
        "from sales",
        first,
        "inner join totals on totals.cust == sales.cust",
        *filters,
        "select a = sales.cust, b = totals.last, c = sales.id",
        "order by a, b, c",
        "limit 7",
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    pair = "CROSS JOIN `prod` AS `prod` INNER JOIN `totals` AS `totals` ON"
    assert (pair in sql) == page
    if page:
        assert (
            "`totals`.`cust` = `sales`.`cust`" in sql
            and "`prod`.`id` = `sales`.`prod`" in sql
        )
        with closing(sqlite3.connect(":memory:")) as connection:
            sqlite.shop(connection, 6000, key=True, indexed=True)
            connection.execute("ANALYZE")
            plan = [step[3] for step in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
            assert any(
                "SCAN sales USING INDEX i_sales_cust" in step for step in plan
            ), plan
            assert any("FOR LAST 2 TERMS OF ORDER BY" in step for step in plan), plan
            full = sql.removesuffix(" LIMIT 7")
            assert (
                connection.execute(sql).fetchall()
                == connection.execute(full).fetchall()[:7]
            )
        sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize("page", [(), ("order by a, b", "limit 7")])
def test_a_shared_join_key_can_start_from_the_groups(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], page: tuple[str, ...]
) -> None:
    """An index on the same lookup key can serve the groups and the table."""
    result = (
        "from sales",
        _OF_PROD,
        "inner join totals on totals.cust == sales.prod",
        _IDS,
        *page,
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    assert "INNER JOIN `totals` AS `totals` ON" in sql
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 6000, key=True, indexed=True)
        connection.execute("ANALYZE")
        plan = [step[3] for step in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
        assert any("i_sales_prod" in step for step in plan), plan
    sqlite.grows_as_the_rows(sql)


@pytest.mark.parametrize("reverse", [False, True])
@pytest.mark.parametrize("filtered", ["", "sales.id", "totals.last"])
def test_a_shared_lookup_page_keeps_both_authored_equalities(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    reverse: bool,
    filtered: str,
) -> None:
    """The extra lookup must keep the authored match, in either direction."""
    table = "sales.prod == prod.id" if reverse else "prod.id == sales.prod"
    group = "sales.prod == totals.cust" if reverse else "totals.cust == sales.prod"
    result = (
        "from sales",
        f"inner join prod on {table}",
        f"inner join totals on {group}",
        *((f"where {filtered} > 687",) if filtered else ()),
        _IDS,
        "order by a, b",
        "limit 7",
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    if filtered == "sales.id":
        assert "CROSS JOIN `prod`" in sql and "CROSS JOIN `totals`" in sql
    else:
        assert "INNER JOIN `prod`" in sql
        sale, total = "`sales`.`prod`", "`totals`.`cust`"
        authored = f"{sale} = {total}" if reverse else f"{total} = {sale}"
        assert (
            f"INNER JOIN `totals` AS `totals` ON {authored} AND {total} = `prod`.`id`"
            in sql
        )
    with closing(sqlite3.connect(":memory:")) as connection:
        sqlite.shop(connection, 6000, key=False, indexed=False)
        plan = [step[3] for step in connection.execute(f"EXPLAIN QUERY PLAN {sql}")]
        searches = [step.split()[1] for step in plan if step.startswith("SEARCH ")]
        if filtered == "sales.id":
            assert any("SCAN sales" in step for step in plan), plan
        else:
            assert searches == ["sales", "prod"], plan
        last = dict(
            connection.execute("SELECT cust, MAX(sale) FROM refunds GROUP BY cust")
        )
        sales = connection.execute("SELECT id, prod FROM sales ORDER BY id")
        expected = [
            (i, last[p])
            for i, p in sales
            if p in last
            and (filtered != "sales.id" or i > 687)
            and (filtered != "totals.last" or last[p] > 687)
        ]
        assert connection.execute(sql).fetchall() == expected[:7]
    sqlite.grows_as_the_rows(sql)


def test_a_shared_lookup_page_can_start_from_a_nonunique_sort_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    result = (
        "from sales",
        _OF_PROD,
        "inner join totals on totals.cust == sales.prod",
        f"{_IDS}, c = sales.cust",
        "order by c, b, a",
        "limit 7",
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    assert "`totals`.`cust` = `sales`.`prod` AND `totals`.`cust` = `prod`.`id`" in sql


@pytest.mark.parametrize(
    ("first", "filters", "limit"),
    [
        ("left join prod on prod.id == sales.prod", (), "limit 7"),
        ("inner join prod on prod.id == sales.cust", (), "limit 7"),
        (_OF_PROD, ("where sales.id * 3 > 687",), "limit 7"),
        (_OF_PROD, ("where sales.id > 687",), "limit 1001"),
    ],
)
def test_a_shared_lookup_page_keeps_the_original_key_outside_two_plain_lookups(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    first: str,
    filters: tuple[str, ...],
    limit: str,
) -> None:
    result = (
        "from sales",
        first,
        "inner join totals on totals.cust == sales.prod",
        *filters,
        _IDS,
        "order by a, b",
        limit,
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    assert "`totals`.`cust` = `sales`.`prod`" in sql


@pytest.mark.parametrize(
    ("where", "linked"), [("sales.id == 7", True), ("sales.cust == 7", False)]
)
def test_a_shared_join_key_keeps_a_filter_on_many_sales_first(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], where: str, linked: bool
) -> None:
    result = (
        "from sales",
        _OF_PROD,
        "inner join totals on totals.cust == sales.prod",
        f"where {where}",
        _IDS,
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    assert ("`totals`.`cust` = `prod`.`id`" in sql) == linked
    assert ("CROSS JOIN `totals`" in sql) != linked


@pytest.mark.parametrize("reverse_table", [False, True])
@pytest.mark.parametrize("reverse_group", [False, True])
def test_a_shared_join_key_preserves_nulls_and_duplicate_matches(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    reverse_table: bool,
    reverse_group: bool,
) -> None:
    header = (
        sqlite.SHOP_HEADER.replace("prod: Int", "prod: Int | None")
        .replace("cust: Int", "cust: Int | None")
        .replace("cat: Int", "cat: Int | None")
    )
    table = "sales.prod == prod.cat" if reverse_table else "prod.cat == sales.prod"
    group = "sales.prod == g.cust" if reverse_group else "g.cust == sales.prod"
    body = f"""
query g:
    from refunds
    group by cust
    select cust, hi = max(sale)

query result:
    from sales
    inner join prod on {table}
    inner join g on {group}
    select sales.id, g.hi
"""
    sql = _last_sql(tmp_path, capsys, body, header)
    assert "`g`.`cust` = `prod`.`cat`" in sql
    with closing(sqlite3.connect(":memory:")) as connection:
        connection.executescript("""
            CREATE TABLE sales(id INTEGER PRIMARY KEY, prod INTEGER);
            CREATE TABLE prod(id INTEGER PRIMARY KEY, cat INTEGER);
            CREATE TABLE refunds(id INTEGER PRIMARY KEY, cust INTEGER, sale INTEGER);
            INSERT INTO sales VALUES (1, NULL), (2, 7), (3, 8), (4, 7);
            INSERT INTO prod VALUES (5, NULL), (6, 7), (7, 7);
            INSERT INTO refunds VALUES (8, NULL, 2), (9, 7, 6), (10, 7, 9);
        """)
        assert sorted(connection.execute(sql)) == [(2, 9), (2, 9), (4, 9), (4, 9)]


@pytest.mark.parametrize(
    "first",
    [
        "left join prod on prod.id == sales.prod",
        "inner join prod on same_value(prod.id, sales.prod)",
        "inner join prod on prod.id == sales.prod + 1",
        "inner join prod on prod.id == sales.cust",
    ],
)
def test_a_shared_join_key_requires_two_plain_inner_equalities(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], first: str
) -> None:
    result = (
        "from sales",
        first,
        "inner join totals on totals.cust == sales.prod",
        _IDS,
    )
    sql = _shop_sql(tmp_path, capsys, result, ())
    assert "`totals`.`cust` = `prod`.`id`" not in sql


@pytest.mark.parametrize("join", ["left", "inner"])
@pytest.mark.parametrize("direct", [True, False])
def test_two_probe_columns_keep_nulls_empty_groups_and_duplicate_matches(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], join: str, direct: bool
) -> None:
    # The sales product must match the first lookup, the customer the second.
    # The two keys need not be equal. An outer match rejects a missing sale.
    header = sqlite.SHOP_HEADER.replace("cust: Int", "cust: Int | None").replace(
        "sale: Int", "sale: Int | None"
    )
    groups = (
        "from refunds\n    group by id\n    select id, hi = max(sale)"
        if direct
        else "from sales\n    group by prod\n    select id = prod, hi = min(id)"
    )
    body = f"""
query pairs:
    from prod
    {join} join sales on sales.prod == prod.id
    select sales.id, sales.cust, prod.cat

query summary:
    {groups}

query result:
    from pairs
    inner join summary on pairs.cust == summary.id
    select pairs.id, pairs.cat, summary.hi
"""
    sql = _last_sql(tmp_path, capsys, body, header)
    bound = "`pairs`.`cust` <= (SELECT MAX(`id`) FROM `summary`)"
    assert ("EXISTS (SELECT 1 FROM `prod`)" in sql and bound in sql) != direct
    assert "GROUP BY" in sql
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales(id INTEGER, cust INTEGER, prod INTEGER);
            CREATE TABLE prod(id INTEGER, cat INTEGER);
            CREATE TABLE refunds(id INTEGER, sale INTEGER);
            INSERT INTO sales VALUES
                (1, 7, 3), (2, NULL, 3), (3, 7, 3), (4, 7, 8),
                (5, 3, 7), (6, 999, 7), (7, -4, 7), (8, 4, 3);
            INSERT INTO refunds VALUES (7, NULL), (3, 80), (-4, 0);
        """)
        assert db.execute(sql).fetchall() == []
        db.execute("INSERT INTO prod VALUES (3, 20), (7, 90), (55, 8)")
        expected = (
            [(1, 20, None), (3, 20, None), (5, 90, 80), (7, 90, 0)]
            if direct
            else [(1, 20, 5), (3, 20, 5), (5, 90, 1)]
        )
        assert sorted(db.execute(sql)) == expected
        # The table breaks its key. Both refunds are one group.
        db.execute("INSERT INTO refunds VALUES (3, 90), (-4, NULL)")
        repeated = [
            (i, cat, 90 if direct and i == 5 else hi) for i, cat, hi in expected
        ]
        assert sorted(db.execute(sql)) == repeated
        db.execute("DELETE FROM refunds")
        if direct:
            assert db.execute(sql).fetchall() == []
        else:
            assert sorted(db.execute(sql)) == expected


def test_a_lookup_cannot_reorder_competing_integer_and_float_failures(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    header = sqlite.SHOP_HEADER.replace(
        "    prod: Int", "    prod: Int\n    frac: Float"
    )
    body = """
query pairs:
    from prod
    left join sales on sales.prod == prod.id
    select sales.cust, n = sales.id * 2, v = sales.frac * sales.frac

query summary:
    from sales
    group by prod
    select id = prod, hi = max(cust)

query result:
    from pairs
    inner join summary on pairs.cust == summary.id
    select pairs.n, pairs.v, summary.hi
"""
    sql = _last_sql(tmp_path, capsys, body, header)
    assert "(SELECT MAX(`id`) FROM `summary`)" not in sql
    scaled = body.replace("sales.frac * sales.frac", "sales.id * 3")
    assert "(SELECT MAX(`id`) FROM `summary`)" in _last_sql(
        tmp_path, capsys, scaled, header
    )
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales(id INTEGER, cust INTEGER, prod INTEGER, frac REAL);
            CREATE TABLE prod(id INTEGER);
            INSERT INTO sales VALUES (9223372036854775807, 1, 1, 0.0), (2, 1, 2, 1e240);
            INSERT INTO prod VALUES (2), (1);
        """)
        with pytest.raises(sqlite3.OperationalError, match="Pietto Float overflow"):
            db.execute(sql).fetchall()


@pytest.mark.parametrize("unique", [True, False])
def test_a_point_limits_counts_only_with_a_declared_key(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], unique: bool
) -> None:
    header = sqlite.SHOP_HEADER.replace("cust: Int", "cust: Int | None")
    if not unique:
        header = header.replace("    k = unique(id)\n", "", 1)
    body = """
query counts:
    from refunds
    group by cust
    select cust, n = count()

query result:
    from sales
    inner join prod on sales.prod == prod.id
    inner join counts on counts.cust == sales.cust
    where 41 == sales.id
    select sales.id, counts.n
"""
    sql = _last_sql(tmp_path, capsys, body, header)
    chosen = "`cust` IN (SELECT `cust` FROM `sales` WHERE `id` = 41)"
    assert (chosen in sql) == unique
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales(id INTEGER, cust INTEGER, prod INTEGER);
            CREATE TABLE prod(id INTEGER);
            CREATE TABLE refunds(id INTEGER, cust INTEGER);
            INSERT INTO prod VALUES (9);
            INSERT INTO refunds VALUES (3, 1), (4, 1), (5, 2), (6, NULL);
        """)
        assert db.execute(sql).fetchall() == []
        db.execute("INSERT INTO sales VALUES (41, NULL, 9)")
        assert db.execute(sql).fetchall() == []
        db.execute("UPDATE sales SET cust = 1")
        assert db.execute(sql).fetchall() == [(41, 2)]
        # The key only chooses the text. A second sale with the id counts too.
        db.execute("INSERT INTO sales VALUES (41, 2, 9)")
        assert sorted(db.execute(sql)) == [(41, 1), (41, 2)]


@pytest.mark.parametrize("unique", [True, False])
def test_a_page_can_visit_a_unique_group_before_a_second_lookup(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], unique: bool
) -> None:
    header = sqlite.SHOP_HEADER
    if not unique:
        header = header.replace("    k = unique(id)\nsource refunds", "source refunds")
    body = """
query amounts:
    from refunds
    group by id
    select id, hi = max(sale)

query result:
    from sales
    inner join prod on sales.prod == prod.id
    inner join amounts on amounts.id == sales.prod
    where sales.id > 10
    select sales.id, sales.cust, prod.cat, amounts.hi
    order by sales.cust, amounts.hi, sales.id
    limit 2
"""
    sql = _last_sql(tmp_path, capsys, body, header)
    assert (sql.index("JOIN `amounts`") < sql.index("JOIN `prod`")) == unique
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales(id INTEGER, cust INTEGER, prod INTEGER);
            CREATE TABLE prod(id INTEGER, cat INTEGER);
            CREATE TABLE refunds(id INTEGER, sale INTEGER);
            INSERT INTO sales VALUES (10, 0, 1), (11, 3, 2), (12, 1, 1),
                (13, 1, 3), (14, 1, 1), (15, 0, 4);
            INSERT INTO prod VALUES (1, 11), (2, 22), (4, 44);
            INSERT INTO refunds VALUES (1, 2), (2, 9), (3, 5);
        """)
        db.execute("INSERT INTO refunds VALUES (1, 0)")
        assert db.execute(sql).fetchall() == [(12, 1, 11, 2), (14, 1, 11, 2)]


def test_skewed_lookups_do_not_rescan_a_dimension_without_a_physical_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = """
query pairs:
    from prod
    left join sales on sales.prod == prod.id
    select sales.id, sales.cust, prod.cat

query summary:
    from refunds
    group by id
    select id, hi = max(sale)

query result:
    from pairs
    inner join summary on summary.id == pairs.cust
    select pairs.id, summary.hi
"""
    sql = _last_sql(tmp_path, capsys, body, sqlite.SHOP_HEADER)
    size = 40_000
    with closing(sqlite3.connect(":memory:")) as db:
        db.executescript("""
            CREATE TABLE sales(id INTEGER, cust INTEGER, prod INTEGER);
            CREATE TABLE prod(id INTEGER, cat INTEGER);
            CREATE TABLE refunds(id INTEGER, sale INTEGER);
            INSERT INTO prod VALUES (0, 3);
        """)
        db.executemany(
            "INSERT INTO refunds VALUES (?, ?)", ((i, i + 3) for i in range(size))
        )
        db.executemany(
            "INSERT INTO sales VALUES (?, 0, ?)",
            ((i, i if i % 10 == 0 else 0) for i in range(size)),
        )
        db.executescript("""
            CREATE INDEX sales_prod ON sales(prod);
            CREATE INDEX sales_cust ON sales(cust);
            ANALYZE;
        """)
        # A scan of all refunds per match needs over a billion instructions.
        # Even building two automatic indexes fits comfortably below the cap.
        db.set_progress_handler(lambda: 1, 200 * size)
        assert sorted(db.execute(sql)) == [
            (i, 3) for i in range(size) if i % 10 or not i
        ]


def _shop_sql(
    tmp_path: Path,
    capsys: Any,
    result: tuple[str, ...],
    joined: tuple[str, ...],
    *,
    queries: str = sqlite.SHOP_QUERIES,
    header: str = sqlite.SHOP_HEADER,
) -> str:
    """The SQL of `result` as one line, from a file with the queries of the shop."""
    path = tmp_path / "shop.pietto"
    body = sqlite.shop_body(result, joined) + queries
    path.write_text(f"{header}\n{body}", encoding="utf-8")
    assert cli.main(["emit-sql", str(path), "--dialect=sqlite", "--format=json"]) == 0
    artifacts = json.loads(capsys.readouterr().out)["artifacts"]
    (sql,) = (item["sql"] for item in artifacts if item["name"] == "result")
    return " ".join(sql.split())


@pytest.mark.parametrize("name", sqlite.UNION_CASES)
def test_a_full_join_beside_a_union_all_of_a_file_keeps_its_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """SQLite copies a SELECT for each operand of a `union all` that it joins, and the copies lose
    the rows that a FULL JOIN behind an INNER one keeps."""
    result, stored, expected = sqlite.UNION_CASES[name]
    sql = _shop_sql(tmp_path, capsys, result, (), queries=sqlite.UNION_QUERIES)
    sqlite.judge_union(sql, stored, expected)


def test_a_guarded_calculation_over_a_union_all_of_a_file_keeps_its_index(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """SQLite builds one over the `union all` that it computes once, for the CAST of its key."""
    result, _, _ = sqlite.UNION_CASES["a calculation that the query guards"]
    sql = _shop_sql(tmp_path, capsys, result, (), queries=sqlite.UNION_QUERIES)
    assert "`both` AS MATERIALIZED ( SELECT CAST(`id` AS INTEGER) AS `id`" in sql
    assert sql.count("CAST(`id` AS INTEGER)") == 2 and "CAST(`rates`" not in sql, sql


@pytest.mark.parametrize("kind", ["inner", "left"])
def test_a_full_join_behind_an_asof_join_beside_a_union_all_of_a_file_keeps_its_rows(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], kind: str
) -> None:
    """The SQL of an asof JOIN is an INNER JOIN with an `on`, of the `asof left join` too."""
    queries = sqlite.TAG_QUERIES.format(kind)
    sql = _shop_sql(tmp_path, capsys, (), (), queries=queries, header=sqlite.TAG_HEADER)
    sqlite.judge_tags(sql)


@pytest.mark.parametrize("name", sqlite.MARKED_CASES)
def test_a_table_of_a_file_joined_before_a_full_join_keeps_its_filter(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    """SQLite writes the table into the JOIN, and an outer JOIN below takes its filter and its
    calculations where a test makes the FULL JOIN a LEFT one."""
    result, (_, kept), expected = sqlite.MARKED_CASES[name]
    sql = _shop_sql(tmp_path, capsys, result, (), queries=sqlite.MARKED_QUERIES)
    sqlite.judge_marked(sql, kept, expected, name in sqlite.MARKED_ONCE)


@pytest.mark.parametrize("name", sqlite.MARKED_LOOKUPS)
def test_a_query_for_one_row_of_a_table_joined_before_a_full_join_finds_it(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], name: str
) -> None:
    result = sqlite.MARKED_LOOKUPS[name]
    sql = _shop_sql(tmp_path, capsys, result, (), queries=sqlite.MARKED_QUERIES)
    sqlite.judge_marked_lookup(sql)


def test_a_table_of_so_many_joins_before_a_full_join_is_computed_once(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    result = sqlite.MARKED_WIDE
    sql = _shop_sql(tmp_path, capsys, result, (), queries=sqlite.MARKED_QUERIES)
    sqlite.judge_marked(sql, 1, [(2,), (3,)], once=True)


@pytest.mark.parametrize("steps", [2, 6, 9, 12])
def test_a_division_in_an_earlier_relation_waits_for_its_readers_branches(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], steps: int
) -> None:
    body = """query q0:
    from items
    select qty, g, v = order_id / qty
"""
    for step in range(1, steps + 1):
        body += f"query q{step}:\n    from q{step - 1}\n    select qty, g, v = v + v\n"
    body += f"""query shown:
    from q{steps}
    select r = 0 if qty == 0 else (1 if g == 0 else v), s = v if qty > 1 else 5
"""
    sql, refusal = _emit(tmp_path, capsys, body)
    assert not refusal
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute(
            "CREATE TABLE items(order_id INTEGER PRIMARY KEY, qty INTEGER, g REAL)"
        )
        db.execute(
            "INSERT INTO items VALUES (1, 0, NULL), (7, 1, NULL), (10, 2, NULL), (12, 3, 0)"
        )
        assert sorted(db.execute(sql)) == [
            (0, 5),
            (1, 4 << steps),
            (5 << steps, 5 << steps),
            (7 << steps, 5),
        ]


def test_a_division_read_only_in_a_later_branch_of_each_of_twelve_outputs(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = """query q0:
    from items
    select qty, v = order_id / qty
"""
    for step in range(1, 7):
        body += f"query q{step}:\n    from q{step - 1}\n    select qty, v = v + v\n"
    body += """query shown:
    from q6
    select:
"""
    body += "".join(f"        r{i} = v if qty > {i} else 0\n" for i in range(12))
    sql, refusal = _emit(tmp_path, capsys, body)
    assert not refusal
    raw, refusal = _emit(tmp_path, capsys, body + "        raw = v\n")
    assert not refusal
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE items(order_id INTEGER PRIMARY KEY, qty INTEGER)")
        db.execute("INSERT INTO items VALUES (1, 0), (12, 3), (24, 12)")
        assert sorted(db.execute(sql)) == [
            (0,) * 12,
            (2 << 6,) * 12,
            (4 << 6,) * 3 + (0,) * 9,
        ]
        with pytest.raises(
            sqlite3.OperationalError, match="Pietto Int division by zero"
        ):
            db.execute(raw).fetchall()


@pytest.mark.parametrize(
    ("condition", "choice", "expected"),
    [
        (
            "any(i.order_id == q6.order_id for i in items)",
            "0 if qty == 0 else v",
            [(1, 0), (10, 320)],
        ),
        ("qty != 0", "v if order_id / qty > 1 else 0", [(10, 320)]),
    ],
)
def test_a_division_read_only_in_a_later_branch_keeps_the_filter_before_its_test(
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
    condition: str,
    choice: str,
    expected: list[tuple[int, int]],
) -> None:
    body = """query q0:
    from items
    select order_id, qty, v = order_id / qty
"""
    for step in range(1, 7):
        body += f"query q{step}:\n    from q{step - 1}\n    select order_id, qty, v = v + v\n"
    body += f"""query shown:
    from q6
    where {condition}
    select order_id, r = {choice}
"""
    sql, refusal = _emit(tmp_path, capsys, body)
    assert not refusal
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute("CREATE TABLE items(order_id INTEGER PRIMARY KEY, qty INTEGER)")
        db.execute("INSERT INTO items VALUES (1, 0), (10, 2)")
        assert sorted(db.execute(sql)) == expected


@pytest.mark.parametrize("named", [False, True])
def test_a_division_read_only_in_a_later_branch_waits_for_a_table_test(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], named: bool
) -> None:
    body = """query q0:
    from items
    select order_id, v = order_id / qty
"""
    for step in range(1, 10):
        body += (
            f"query q{step}:\n    from q{step - 1}\n    select order_id, v = v + v\n"
        )
    zero = "any(i.order_id == q9.order_id and i.qty == 0 for i in items)"
    body += "query shown:\n    from q9\n"
    if named:
        body += f"    let zero = {zero}\n"
        zero = "zero"
    body += f"    select order_id, r = 0 if {zero} else v\n"
    sql, refusal = _emit(tmp_path, capsys, body)
    assert not refusal
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute(
            "CREATE TABLE items(order_id INTEGER PRIMARY KEY, qty INTEGER, g REAL)"
        )
        db.execute("INSERT INTO items VALUES (1, 0, NULL), (7, 1, NULL), (10, 2, 0)")
        assert sorted(db.execute(sql)) == [(1, 0), (7, 7 << 9), (10, 5 << 9)]


def test_a_division_read_in_both_inner_arms_waits_for_the_outer_branch(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    body = """query q0:
    from items
    select qty, g, v = order_id / qty
"""
    for step in range(1, 13):
        body += (
            f"query q{step}:\n    from q{step - 1}\n"
            "    select qty, g, v = v + 1 if g == 0 else v + 2\n"
        )
    body += """query shown:
    from q12
    select r = 0 if qty == 0 else v
"""
    sql, refusal = _emit(tmp_path, capsys, body)
    assert not refusal
    with closing(sqlite3.connect(":memory:")) as db:
        db.execute(
            "CREATE TABLE items(order_id INTEGER PRIMARY KEY, qty INTEGER, g REAL)"
        )
        db.execute("INSERT INTO items VALUES (1, 0, NULL), (10, 2, NULL), (12, 3, 0)")
        assert sorted(db.execute(sql)) == [(0,), (16,), (29,)]
