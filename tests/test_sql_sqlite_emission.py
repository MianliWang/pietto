from __future__ import annotations

import json
from pathlib import Path
from typing import Any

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
        + "query bad:\n    from users\n    select:\n        x = id % 2\n\n"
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
        "        nought = 0.0\n        tenth = 0.1\n"
        "        big = 1000000000000000000000000000000.0\n"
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
    assert "DESC NULLS FIRST" in sql and "LIMIT 2" in sql
    assert "`users`.`score` NOT IN (0.0, NULL)" in sql
    assert "COUNT(DISTINCT `users`.`score`)" in sql


@pytest.mark.parametrize(
    ("condition", "code"),
    [("score in (1, 2)", "PIE-S2105"), ("0 <= score <= 10", "PIE-B1000")],
)
def test_filter_does_not_coerce_wide_integer_options_to_float(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], condition: str, code: str
) -> None:
    path = tmp_path / "mixed.pietto"
    path.write_text(
        HEADER + f"query q:\n    from users\n    where {condition}\n    select id\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert code in captured.err and not captured.out


@pytest.mark.parametrize(
    "expression",
    [
        "len(name)",
        "substr(name, 2, 1)",
        'replace(name, name, "a")',
    ],
)
def test_text_calls_require_their_nul_guarantees(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], expression: str
) -> None:
    path = tmp_path / "text.pietto"
    path.write_text(
        HEADER + f"query q:\n    from users\n    select v = {expression}\n",
        encoding="utf-8",
    )
    assert cli.main(["emit-sql", str(path), "--dialect", "sqlite"]) == 1
    captured = capsys.readouterr()
    assert "PIE-B1000" in captured.err and not captured.out


_ITEMS = """shape Item:
    order_id: Int
    qty: Int
    f: Float
    g: Float | None
    seen: Timestamp

shape Order:
    id: Int
    region: Text
    at: Timestamp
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
_YET = "SQLite single-file SQL has no {} yet"
_NO_RELATION = (
    "SQLite single-file SQL reads a sqlite.table source directly; "
    "a table or query that reads another is not supported yet"
)


@pytest.mark.parametrize(
    ("body", "reason"),
    [
        ("select x = qty / 2", _YET.format("Int / Int")),
        ("select x = qty % 2", _YET.format("Int % Int")),
        ("select x = f % 2.0", _YET.format("Float % Float")),
        ("select x = sum(qty) * 2", _YET.format("aggregate inside an expression")),
        (
            "let o = orders\n    asof left join o on o.id == items.order_id and items.seen >= o.at\n"
            "    select x = o.id",
            _YET.format("asof JOIN"),
        ),
        (
            "where any(o.id == items.order_id for o in orders)\n    select qty",
            _YET.format("`any(...)` read"),
        ),
        (
            "let o = named\n    left join o on o.id == items.order_id\n"
            "    select x = o.id",
            _NO_RELATION,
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
            _nested("qty", "1 + (1 if qty <= order_id <= {} else 0)", 125)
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
