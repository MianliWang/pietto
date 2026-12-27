from __future__ import annotations

import json
from pathlib import Path
from typing import Any, cast

import pytest

from _pietto_sql_mysql_case import mysql_lower
import _pietto_cli_public as cli_public
from _pietto_sql_emission_document import MYSQL_HINT, mysql_hint

import pietto.cli as cli

REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
POSTGRES_INPUT = Path("tests/fixtures/phase21/postgres_group_by_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase21/mysql_group_by_aggregate.pietto")
POSTGRES_GOLDEN = "emit_sql_group_by_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_group_by_aggregate.sql"


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect"),
    [
        (POSTGRES_INPUT, POSTGRES_GOLDEN, "postgres"),
        (MYSQL_INPUT, MYSQL_GOLDEN, "mysql"),
    ],
)
def test_direct_group_by_sql_matches_reviewed_golden(
    input_path: Path,
    golden_name: str,
    dialect: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.text.startswith("-- revenue_by_status\n")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_text_group_by_sql_matches_reviewed_golden(
    input_path: Path,
    dialect: str,
    golden_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["emit-sql", str(input_path), "--dialect", dialect]) == 0

    captured = capsys.readouterr()
    assert captured.err == ""
    assert captured.out.encode("utf-8") == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_json_group_by_sql_success_preserves_v1_shape(
    input_path: Path,
    dialect: str,
    golden_name: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(input_path),
                "--dialect",
                dialect,
                "--format",
                "json",
            ]
        )
        == 0
    )

    result = _read_json(capsys)

    assert set(result) == {
        "schema_version",
        "command",
        "ok",
        "path",
        "dialect",
        "diagnostics",
        "cli_errors",
        "artifacts",
        "output",
    }
    assert result["schema_version"] == 1
    assert result["command"] == "emit-sql"
    assert result["ok"] is True
    assert result["dialect"] == dialect
    assert result["diagnostics"] == []
    assert result["cli_errors"] == []
    assert result["output"] is None
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts == [
        {
            "kind": "relation",
            "name": "revenue_by_status",
            "sql": _golden_sql(golden_name),
        }
    ]


@pytest.mark.parametrize(
    ("input_path", "dialect", "golden_name"),
    [
        (POSTGRES_INPUT, "postgres", POSTGRES_GOLDEN),
        (MYSQL_INPUT, "mysql", MYSQL_GOLDEN),
    ],
)
def test_cli_json_group_by_sql_output_writes_exact_sql(
    input_path: Path,
    dialect: str,
    golden_name: str,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    output_path = tmp_path / f"{dialect}-group-by.sql"
    monkeypatch.chdir(REPO_ROOT)

    assert (
        cli.main(
            [
                "emit-sql",
                str(input_path),
                "--dialect",
                dialect,
                "--format",
                "json",
                "--output",
                str(output_path),
            ]
        )
        == 0
    )

    result = _read_json(capsys)

    assert result["ok"] is True
    assert result["diagnostics"] == []
    assert result["output"] == {"path": str(output_path), "written": True}
    artifacts = cast(list[dict[str, object]], result["artifacts"])
    assert artifacts[0]["sql"] == _golden_sql(golden_name)
    assert output_path.read_bytes() == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("input_path", "dialect"),
    [
        (POSTGRES_INPUT, "postgres"),
        (MYSQL_INPUT, "mysql"),
    ],
)
def test_cli_check_succeeds_for_valid_grouped_relation(
    input_path: Path,
    dialect: str,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    del dialect
    monkeypatch.chdir(REPO_ROOT)

    assert cli.main(["check", str(input_path)]) == 0

    captured = capsys.readouterr()
    assert captured.out == f"OK: {input_path}\n"
    assert captured.err == ""


@pytest.mark.parametrize(
    ("body", "expected_codes"),
    [
        (
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        customer_id\n"
            "        total = count()\n",
            ["PIE-S2318"],
        ),
        (
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        label = any(o.amount > 1 for o in orders)\n"
            "        total = count()\n",
            ["PIE-S2319"],
        ),
        (
            "    group by:\n        status\n    select:\n        status\n",
            ["PIE-S2320"],
        ),
        (
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n"
            "    order by:\n"
            "        sum(amount) desc\n",
            ["PIE-S2321"],
        ),
        (
            "    group by:\n"
            "        status\n"
            "        orders.status\n"
            "    select:\n"
            "        status\n"
            "        total = count()\n",
            ["PIE-S2317"],
        ),
        (
            "    group by:\n"
            "        missing\n"
            "    select:\n"
            "        missing\n"
            "        total = count()\n",
            ["PIE-S2102"],
        ),
        (
            "    group by:\n"
            "        status\n"
            "    select:\n"
            "        status\n"
            "        revenue = sum(1)\n",
            ["PIE-S2315"],
        ),
    ],
)
def test_invalid_grouped_relations_fail_semantically_before_sql(
    body: str,
    expected_codes: list[str],
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    path = tmp_path / "invalid-grouped.pietto"
    path.write_text(_invalid_grouped_source(body), encoding="utf-8")

    assert (
        cli.main(
            [
                "emit-sql",
                str(path),
                "--dialect",
                "postgres",
                "--format",
                "json",
            ]
        )
        == 1
    )

    result = _read_json(capsys)
    diagnostics = cast(list[dict[str, object]], result["diagnostics"])
    codes = [diagnostic["code"] for diagnostic in diagnostics]

    assert result["ok"] is False
    assert codes == expected_codes
    assert "PIE-S2316" not in codes
    assert "PIE-B1000" not in codes
    assert result["artifacts"] == []


@pytest.mark.parametrize(
    ("connector", "dialect", "expected_from"),
    [
        ("postgres.table", "postgres", 'FROM "grouped_orders"'),
        ("mysql.table", "mysql", "FROM `grouped_orders`"),
    ],
)
def test_downstream_from_grouped_relation_defines_it_as_a_cte(
    connector: str,
    dialect: str,
    expected_from: str,
    tmp_path: Path,
) -> None:
    result = _emit(tmp_path, _grouped_chain_source(connector), dialect)

    assert result["diagnostics"] == []
    artifacts = result["artifacts"]
    assert [artifact["name"] for artifact in artifacts] == [
        "grouped_orders",
        "downstream",
    ]
    downstream_sql = artifacts[1]["sql"]
    assert downstream_sql.endswith(expected_from)
    # Only the statement's own SELECT has the hint, not the CTE's.
    hint = f" {MYSQL_HINT}" if dialect == "mysql" else ""
    assert downstream_sql.startswith(
        f"WITH {expected_from.removeprefix('FROM ')} AS (\n"
        f"{artifacts[0]['sql'].replace(hint, '', 1)}\n)\nSELECT{hint}\n"
    )
    assert downstream_sql.count("SELECT") == 2
    assert downstream_sql.count("GROUP BY") == 1


def test_postgres_group_keys_render_in_ir_source_order_with_qualified_alias(
    tmp_path: Path,
) -> None:
    result = _emit(
        tmp_path,
        "shape Order:\n"
        "    status: Text\n"
        "    region: Text | None\n"
        'source orders: Order = postgres.table("orders")\n'
        "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "        orders.region\n"
        "    select:\n"
        "        status\n"
        "        bucket = orders.region\n"
        "        total = count()\n"
        "    order by status, bucket\n"
        "    limit 10\n",
        "postgres",
    )

    assert result["diagnostics"] == []
    assert result["artifacts"][0]["sql"] == (
        "SELECT\n"
        '    "status" AS "status",\n'
        '    "orders"."region" AS "bucket",\n'
        '    COUNT(*) AS "total"\n'
        'FROM "orders" AS "orders"\n'
        "GROUP BY\n"
        '    "status",\n'
        '    "orders"."region"\n'
        "ORDER BY\n"
        '    "status" ASC,\n'
        '    "orders"."region" ASC\n'
        "LIMIT 10"
    )


@pytest.mark.parametrize(
    ("connector", "dialect", "q"),
    (("postgres.table", "postgres", '"'), ("mysql.table", "mysql", "`")),
)
def test_single_file_float_group_by_and_zero_literal_keep_their_bytes(
    connector: str, dialect: str, q: str, tmp_path: Path
) -> None:
    """B3: single-file Float GROUP BY is the target's own GROUP BY, which puts
    -0.0 and 0.0 in one group, on MySQL of a key with one zero, and shows 0.0 for
    both; a single-file `-0.0` stays bare SQL text."""
    result = _emit(
        tmp_path,
        "shape M:\n    price: Float\n"
        f'source m: M = {connector}("m")\n'
        "table grouped:\n    from m\n    group by:\n        price\n"
        "    select:\n        price\n        n = count()\n"
        "table zero:\n    from m\n    select:\n        z = -0.0\n",
        dialect,
    )
    assert result["diagnostics"] == []
    grouped, zero = (artifact["sql"] for artifact in result["artifacts"])
    select = f"SELECT {MYSQL_HINT}" if dialect == "mysql" else "SELECT"
    shown, key = (
        ("ANY_VALUE(`price`) + 0", "`price` + 0")
        if dialect == "mysql"
        else ('"price" + 0', '"price"')
    )
    assert grouped == (
        f"{select}\n"
        f"    {shown} AS {q}price{q},\n"
        f"    COUNT(*) AS {q}n{q}\n"
        f"FROM {q}m{q}\n"
        f"GROUP BY\n    {key}"
    )
    assert zero == f"{select}\n    -0.0 AS {q}z{q}\nFROM {q}m{q}"


@pytest.mark.parametrize(
    ("dialect", "select", "tail"),
    (
        (
            "postgres",
            'SELECT DISTINCT\n    "price" + 0 AS "price"\nFROM "m"\n',
            'ORDER BY\n    "price" + 0 ASC',
        ),
        (
            "mysql",
            f"SELECT {MYSQL_HINT}\n    ANY_VALUE(`price`) + 0 AS `price`\nFROM `m`\n",
            "GROUP BY\n    `price` + 0\nORDER BY\n    ANY_VALUE(`m`.`price`) ASC",
        ),
        (
            "sqlite",
            "SELECT DISTINCT\n    `m`.`price` + 0 AS `price`\nFROM `m`\n",
            "ORDER BY\n    `m`.`price` ASC NULLS LAST",
        ),
    ),
)
def test_a_single_file_distinct_of_a_float_has_one_zero(
    dialect: str, select: str, tail: str, tmp_path: Path
) -> None:
    """The zero is an integer, so that a DECIMAL or BIGINT column stays exact."""
    result = _emit(
        tmp_path,
        f'shape M:\n    price: Float\nsource m: M = {dialect}.table("m")\n'
        "query prices:\n    from m\n    select distinct price\n    order by price\n",
        dialect,
    )
    assert result["diagnostics"] == []
    assert [artifact["sql"] for artifact in result["artifacts"]] == [select + tail]


@pytest.mark.parametrize("dialect", ("postgres", "mysql"))
def test_a_single_file_quantile_of_a_float_has_one_zero(
    dialect: str, tmp_path: Path
) -> None:
    """PERCENTILE_CONT gives the zero of the row that its sort put there."""
    result = _emit(
        tmp_path,
        f'shape M:\n    price: Float\n    qty: Int\nsource m: M = {dialect}.table("m")\n'
        "query q:\n    from m\n    select:\n        a = median(price)\n"
        "        b = quantile(price, 0.9)\n        c = -median(price)\n"
        "        d = median(qty)\n",
        dialect,
    )
    assert result["diagnostics"] == []
    shown = result["artifacts"][0]["sql"].splitlines()[1:5]
    if dialect == "postgres":
        middle = 'PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY "price")'
        assert shown[0] == f'    {middle} + 0 AS "a",'
        assert shown[1].endswith('(ORDER BY "price") + 0 AS "b",')
        assert shown[2] == f'    -({middle} + 0) AS "c",'
        assert shown[3].endswith(' AS double precision)) AS "d"')
    else:
        assert [line.count(" + 0") for line in shown] == [1, 1, 1, 0]


_DIALECTS = (
    ("postgres.table", "postgres", "PostgreSQL"),
    ("mysql.table", "mysql", "MySQL"),
)


@pytest.mark.parametrize(("connector", "dialect", "target"), _DIALECTS)
def test_relation_over_a_source_without_a_shape_counting_its_rows_fails_closed(
    connector: str,
    dialect: str,
    target: str,
    tmp_path: Path,
) -> None:
    result = _emit(
        tmp_path,
        f'source items = {connector}("shop.items")\n'
        "query total:\n"
        "    from items\n"
        "    select:\n"
        "        n = count()\n"
        "    limit 1\n"
        "table kinds:\n"
        "    from items\n"
        "    group by:\n"
        "        kind\n"
        "        items.shop\n"
        "    select:\n"
        "        kind\n"
        "        n = count()\n"
        "    having:\n"
        "        n > 1 and n < 10\n"
        "query per_kind:\n"
        "    from kinds\n"
        "    group by kind\n"
        "    select:\n"
        "        k = kinds.kind\n"
        "        c = count()\n",
        dialect,
    )

    assert result["artifacts"] == []
    assert _errors(result) == [
        (
            "PIE-B1000",
            f"{target} SQL emission is not implemented for RelationIR: {name}. "
            + reason,
            line,
            1,
        )
        for name, reason, line in (
            ("total", f"Unsupported {target} function identity: count", 2),
            ("kinds", f"{target} result predicate requires a known Bool type", 7),
            ("per_kind", f"Unsupported {target} function identity: count", 17),
        )
    ]


@pytest.mark.parametrize(("connector", "dialect", "target"), _DIALECTS)
@pytest.mark.parametrize("grouped", [False, True])
def test_reader_of_unknown_count_output_does_not_enable_aggregate_emission(
    connector: str,
    dialect: str,
    target: str,
    grouped: bool,
    tmp_path: Path,
) -> None:
    result = _emit(
        tmp_path,
        f'source items = {connector}("shop.items")\n'
        "query q:\n    from items\n"
        + ("    group by kind\n" if grouped else "")
        + "    select:\n        n = count()\n"
        "query r:\n    from q\n    where n\n"
        "    select:\n        m = len(n)\n",
        dialect,
    )
    assert _errors(result) == [
        # r defines q, the query it reads, as a CTE, so q's refusal is r's too.
        (
            "PIE-B1000",
            f"{target} SQL emission is not implemented for RelationIR: {name}. "
            f"Unsupported {target} function identity: count",
            line,
            1,
        )
        for name, line in (("q", 2), ("r", 7 if grouped else 6))
    ]
    assert result["artifacts"] == []


@pytest.mark.parametrize(("connector", "dialect", "target"), _DIALECTS)
def test_relation_over_a_source_without_a_shape_reading_its_fields_fails_as_before(
    connector: str,
    dialect: str,
    target: str,
    tmp_path: Path,
) -> None:
    result = _emit(
        tmp_path,
        f'source items = {connector}("shop.items")\n'
        "def f(v: Text) -> Int: return len(v)\n"
        "query a:\n"
        "    from items\n"
        "    where f(x) > 1\n"
        "    select:\n"
        "        n = count()\n"
        "query b:\n"
        "    from items\n"
        "    let x = 1\n"
        "    where len(items.x) > x\n"
        "    select:\n"
        "        n = count(items.x + 1)\n"
        "query q:\n"
        "    from items\n"
        "    select:\n"
        "        o3 = sum(y - 2)\n"
        "query r:\n"
        "    from q\n"
        "    select:\n"
        "        k = count(len(o3))\n"
        "query counted:\n"
        "    from items\n"
        "    group by kind\n"
        "    select:\n"
        "        kind\n"
        "        c = count(x)\n"
        "        s = sum(x)\n"
        "query ok:\n"
        "    from items\n"
        "    group by kind\n"
        "    select:\n"
        "        kind\n"
        "        n = count()\n",
        dialect,
    )

    # Check passes; all aggregates retain the original emission refusal.
    def refused(name: str, function: str, line: int) -> tuple[str, str, int, int]:
        return (
            "PIE-B1000",
            f"{target} SQL emission is not implemented for RelationIR: {name}. "
            f"Unsupported {target} function identity: {function}",
            line,
            1,
        )

    assert _errors(result) == [
        refused("a", "count", 3),
        refused("b", "count", 8),
        refused("q", "sum", 14),
        refused("r", "count", 18),
        refused("counted", "count", 22),
        refused("ok", "count", 29),
    ]
    assert result["artifacts"] == []


def _emit(tmp_path: Path, source: str, dialect: str) -> Any:
    """`emit-sql --format json` of a source whose check reports no error."""
    run = cli_public.emit_sql(tmp_path, source, dialect, "--format", "json")
    assert run.err == b""
    return run.json


def _errors(result: Any) -> list[tuple[str, str, int, int]]:
    return [
        (
            item["code"],
            item["message"],
            item["location"]["line"],
            item["location"]["column"],
        )
        for item in result["diagnostics"]
        if item["severity"] == "error"
    ]


def _invalid_grouped_source(body: str) -> str:
    return (
        "shape Order:\n"
        "    status: Text\n"
        "    customer_id: Text\n"
        "    amount: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        "table grouped_orders:\n"
        "    from orders\n"
        f"{body}"
    )


def _grouped_chain_source(connector: str) -> str:
    return (
        "shape Order:\n"
        "    status: Text\n"
        "    amount: Int\n"
        f'source orders: Order = {connector}("orders")\n'
        "table grouped_orders:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        "        status\n"
        "        total = count()\n"
        "query downstream:\n"
        "    from grouped_orders\n"
        "    select:\n"
        "        status\n"
        "        total\n"
    )


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_sql(name: str) -> str:
    """The SQL of a one-artifact golden, without its `--` name line and `;`."""

    return _golden_text(name).split("\n", 1)[1].removesuffix(";\n")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()


def _read_json(capsys: pytest.CaptureFixture[str]) -> dict[str, object]:
    captured = capsys.readouterr()
    assert captured.err == ""
    return cast(dict[str, object], json.loads(captured.out))


COMPUTED_KEY_SOURCE_PREFIX = (
    "shape Order:\n"
    "    id: Int\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    status: Text\n"
    "    region: Text | None\n"
    "    active: Bool\n"
    'source orders: Order = postgres.table("orders")\n'
)


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
@pytest.mark.parametrize(
    "value", ["amount + tax", "lower(region)", "1", "-1", '"all"', "amount in ()"]
)
def test_computed_group_key_emits_with_dependencies_and_distinct_binding_identity(
    dialect: str, value: str, tmp_path: Path
) -> None:
    prefix = COMPUTED_KEY_SOURCE_PREFIX.replace("postgres.table", dialect + ".table")
    source = (
        "query grouped_orders:\n    from orders\n"
        f"    let first = {value}\n    let second = {value}\n"
        "    group by first, second\n    select a = first, b = second, n = count()\n"
        "    order by a\n"
    )
    result = _emit(tmp_path, prefix + source, dialect)
    assert (result["ok"], result["diagnostics"]) == (True, [])
    (artifact,) = result["artifacts"]
    assert artifact["kind"] == "relation"
    sql = artifact["sql"]
    select, rest = sql.removeprefix("SELECT\n").split("\nFROM ", 1)
    group_by, order_by = rest.split("\nGROUP BY\n", 1)[1].split("\nORDER BY\n", 1)
    # Each binding is its own key and its own output.
    keys = group_by.split(",\n")
    assert len(keys) == 2
    assert len(select.split(",\n")) == 3
    # A bare constant would be a SELECT position or an error in both clauses.
    key = keys[0]
    if dialect == "mysql" and value == "lower(region)":
        # Beside its test for None the key is no whole ORDER BY item. It is grouped by its
        # bytes, so ANY_VALUE reads it.
        binary = " COLLATE utf8mb4_0900_bin"
        read = f"ANY_VALUE({key.strip().removesuffix(binary)})"
        key = f"    ({read}) IS NULL, {read}{binary}"
    elif dialect == "mysql" and value == '"all"':
        assert key == "    COALESCE('all', 'all') COLLATE utf8mb4_0900_bin"
        key = "    ANY_VALUE('all') COLLATE utf8mb4_0900_bin"
    assert order_by == key + " ASC"
    constant = value in {"1", "-1", "amount in ()"}
    assert order_by.startswith("    COALESCE(") == (
        constant or value == '"all"' and dialect != "mysql"
    )


def test_computed_key_can_depend_on_multiple_earlier_lets(tmp_path: Path) -> None:
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX + "query grouped_orders:\n    from orders\n"
        "    let base = orders.amount + orders.tax\n"
        "    let factor = 2\n    let bucket = base * factor\n"
        "    group by bucket\n    select bucket, n = count()\n",
        "postgres",
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    (artifact,) = result["artifacts"]
    assert artifact["kind"] == "relation"
    sql = artifact["sql"]
    assert "GROUP BY" in sql and "COUNT(*)" in sql


@pytest.mark.parametrize("operator", ["and", "or"])
def test_postgres_keeps_a_key_whole_at_the_head_of_a_longer_test(
    operator: str, tmp_path: Path
) -> None:
    """PostgreSQL reads `(a AND b) AND c` as one AND of three, in which it finds no key
    `a AND b` (error 42803)."""
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX + "query grouped_orders:\n    from orders\n"
        f"    let both = amount > 1 {operator} tax > 1\n    group by both\n"
        f"    select:\n        both\n        first = both {operator} count() > 1\n"
        f"        last = count() > 1 {operator} both\n",
        "postgres",
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    sql = result["artifacts"][0]["sql"]
    join = operator.upper()
    key = f'("amount" > 1) {join} ("tax" > 1)'
    assert f'(({key}) = TRUE) {join} (COUNT(*) > 1) AS "first"' in sql
    assert f'(COUNT(*) > 1) {join} ({key}) AS "last"' in sql
    assert sql.endswith(f"GROUP BY\n    {key}")


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_constant_group_key_orders_by_its_value_after_qualify(
    dialect: str, tmp_path: Path
) -> None:
    """The ORDER BY beside a QUALIFY stands outside its derived table, where a bare 2 is
    the second column too."""
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX.replace("postgres.table", dialect + ".table")
        + "def two() -> Int: return 2\n"
        "query grouped_orders:\n    from orders\n    let k = two()\n"
        "    group by k, status\n    select n = count(), a = k, status\n"
        "    qualify rank() window(order by n) < 3\n    order by a desc\n",
        dialect,
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    sql = result["artifacts"][0]["sql"]
    assert sql.endswith("\nORDER BY\n    COALESCE(2, 2) DESC")


@pytest.mark.parametrize("dialect", ["postgres", "mysql"])
def test_a_none_under_a_test_of_an_aggregate_stands_in_the_sql(
    dialect: str, tmp_path: Path
) -> None:
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX.replace("postgres.table", dialect + ".table")
        + "query grouped_orders:\n    from orders\n    group by status\n"
        "    select status, v = None if count() > 1 else None\n",
        dialect,
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    sql = result["artifacts"][0]["sql"]
    assert "CASE WHEN (COUNT(*) > 1) THEN NULL ELSE NULL END AS " in sql


def _mysql_grouped(tmp_path: Path, body: str) -> str:
    """The MySQL SQL of one query over `orders`, on one line."""
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX.replace("postgres.table", "mysql.table")
        + "query grouped_orders:\n    from orders\n"
        + body,
        "mysql",
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    return " ".join(result["artifacts"][0]["sql"].split())


def test_mysql_reads_a_computed_group_key_inside_an_expression_by_min(
    tmp_path: Path,
) -> None:
    """MySQL knows a computed key only as a whole SELECT or ORDER BY item: it refused an
    output or an ORDER BY that computes further over it (1055) and a HAVING (1054)."""
    assert _mysql_grouped(
        tmp_path,
        "    let bucket = amount - 2\n    group by bucket\n"
        "    select bucket, twice = bucket * 2, more = count() + bucket, top = max(bucket)\n"
        "    having twice > 0 and top != 7\n    order by twice desc, bucket\n",
    ) == (
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `amount` - 2 AS `bucket`, MIN(`amount` - 2) * 2 AS `twice`, "
        "COUNT(*) + MIN(`amount` - 2) AS `more`, MAX((`amount` - 2)) AS `top` "
        "FROM `orders` GROUP BY `amount` - 2 "
        "HAVING ((MIN(`amount` - 2) * 2) > 0) AND (MAX((`amount` - 2)) <> 7) "
        "ORDER BY MIN(`amount` - 2) * 2 DESC, `amount` - 2 ASC"
    )


ANY_KEY = (
    "EXISTS (SELECT 1 FROM `orders` AS `_pietto_value_1` WHERE "
    "`_pietto_value_1`.`id` = `orders`.`amount`)"
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        pytest.param(
            "    let k = lower(region)\n    group by k\n"
            '    select region = concat(k, "!"), n = count()\n    order by region\n',
            f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ CONCAT(ANY_VALUE({mysql_lower('`region`')}), '!') AS `region`, COUNT(*) AS `n` "
            f"FROM `orders` GROUP BY {mysql_lower('`region`')} COLLATE utf8mb4_0900_bin "
            f"ORDER BY (CONCAT(ANY_VALUE({mysql_lower('`orders`.`region`')}), '!')) IS NULL, "
            f"CONCAT(ANY_VALUE({mysql_lower('`orders`.`region`')}), '!') "
            "COLLATE utf8mb4_0900_bin ASC",
            id="a Text key, in an output with the name of its field",
        ),
        pytest.param(
            "    let k = amount > 2\n    group by k\n"
            "    select yes = coalesce(k, False), n = count()\n    having yes == True\n",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ COALESCE(MIN(`amount` > 2), FALSE) AS `yes`, COUNT(*) AS `n` "
            "FROM `orders` GROUP BY `amount` > 2 "
            "HAVING COALESCE(MIN(`amount` > 2), FALSE) = TRUE",
            id="a Bool key",
        ),
        pytest.param(
            "    let low = amount - 2\n    let k = low * tax\n    group by low, k\n"
            "    select both = k + low, n = count()\n",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ MIN((`amount` - 2) * `tax`) + MIN(`amount` - 2) AS `both`, COUNT(*) AS `n` "
            "FROM `orders` GROUP BY `amount` - 2, (`amount` - 2) * `tax`",
            id="a key inside a key",
        ),
        pytest.param(
            "    let k = any(o.id == orders.amount for o in orders)\n    group by k\n"
            "    select k, n = count()\n    order by k\n",
            f"SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ MIN({ANY_KEY}) AS `k`, COUNT(*) AS `n` FROM `orders` AS `orders` "
            f"GROUP BY {ANY_KEY} ORDER BY MIN({ANY_KEY}) ASC",
            id="an any(...) key, unknown to MySQL as a whole item too",
        ),
        pytest.param(
            "    let k = None + amount\n    group by k\n"
            "    select half = k * 0.5, n = count()\n",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ CAST(MIN(CAST(NULL AS SIGNED) + `amount`) * 0.5 AS DECIMAL(20, 1)) AS `half`, "
            "COUNT(*) AS `n` FROM `orders` GROUP BY CAST(NULL AS SIGNED) + `amount`",
            id="a key that is always None, with its number type",
        ),
        pytest.param(
            "    let k = amount - 2\n    let one = 1\n    group by k, amount, one\n"
            "    select twice = k * 2, next = one + 1, n = count()\n    having twice > 0\n",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ (`amount` - 2) * 2 AS `twice`, 1 + 1 AS `next`, COUNT(*) AS `n` "
            "FROM `orders` GROUP BY `amount` - 2, `amount`, COALESCE(1, 1) "
            "HAVING ((`amount` - 2) * 2) > 0",
            id="a key over another key and a constant, known to MySQL",
        ),
        pytest.param(
            # The GROUP BY writes a Float or Text key as another value, which MySQL
            # knows in neither its own key nor a key over it.
            "    let k = Float(amount)\n    let size = len(status)\n"
            "    group by amount, status, k, size\n"
            "    select v = k + 1.0, s = size + 1, n = count()\n    having v > 0.0\n",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ (ANY_VALUE(CAST(`amount` AS DOUBLE)) + 0) + 1.0e0 AS `v`, "
            "MIN(CHAR_LENGTH(`status`)) + 1 AS `s`, COUNT(*) AS `n` FROM `orders` "
            "GROUP BY `amount`, `status` COLLATE utf8mb4_0900_bin, "
            "CAST(`amount` AS DOUBLE) + 0, CHAR_LENGTH(`status`) "
            "HAVING (MIN(CAST(`amount` AS DOUBLE)) + 1.0e0) > 0.0e0",
            id="a Float key over an Int key and an Int key over a Text key",
        ),
        pytest.param(
            "    let k = amount - 2\n    group by k\n    select twice = k * 2, n = count()\n"
            "    qualify rank() window(order by n) < 3 and twice > 0\n",
            "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ `twice`, `n` FROM ( SELECT MIN(`amount` - 2) * 2 AS `twice`, "
            "COUNT(*) AS `n`, CAST(RANK() OVER (ORDER BY COUNT(*) ASC) AS SIGNED) AS "
            "`__pietto_qualify_0` FROM `orders` GROUP BY `amount` - 2 ) AS `__pietto_qualify` "
            "WHERE (`__pietto_qualify_0` < 3) AND (`twice` > 0)",
            id="before a QUALIFY",
        ),
    ],
)
def test_mysql_reads_each_form_of_computed_group_key(
    tmp_path: Path, body: str, expected: str
) -> None:
    assert _mysql_grouped(tmp_path, body) == expected


def test_mysql_groups_by_a_float_column_of_a_relation_as_it_is_computed(
    tmp_path: Path,
) -> None:
    """`amount * 0.5` is a DECIMAL to MySQL, which has one zero, so the key is the column
    itself; `Float(amount)` is a DOUBLE."""
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX.replace("postgres.table", "mysql.table")
        + "table low:\n    from orders\n"
        "    select half = amount * 0.5, whole = Float(amount)\n"
        "query grouped_low:\n    from low\n    group by half, whole\n"
        "    select half, whole, n = count()\n",
        "mysql",
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    sql = " ".join(result["artifacts"][-1]["sql"].split())
    assert sql.endswith(
        "`half` AS `half`, ANY_VALUE(`whole`) + 0 AS `whole`, COUNT(*) AS `n` "
        "FROM `low` GROUP BY `half`, `whole` + 0"
    )


@pytest.mark.parametrize(
    ("body", "column", "key"),
    [
        (
            "    group by status\n    select status, k = min(half)\n",
            "MIN(`half`) AS `k`",
            "`k`",
        ),
        (
            "    group by status\n    select status, k = max(whole)\n",
            "MAX(`whole`) + 0 AS `k`",
            "`k` + 0",
        ),
        (
            "    group by status\n    select status, k = min(half) * 2.0\n",
            "CAST(MIN(`half`) * 2.0 AS DECIMAL(22, 2)) AS `k`",
            "`k`",
        ),
        (
            "    group by status\n    select status, k = pvariance(whole)\n",
            "VAR_POP(`whole`) AS `k`",
            "`k` + 0",
        ),
        (
            "    select:\n        status\n        k = max(half) window(partition by amount)\n",
            "MAX(`half`) OVER (PARTITION BY `amount`) AS `k`",
            "`k`",
        ),
        (
            "    select:\n        status\n        k = min(whole) window(partition by amount)\n",
            "MIN(`whole`) OVER (PARTITION BY `amount`) + 0 AS `k`",
            "`k` + 0",
        ),
        (
            "    select:\n        status\n        k = lag(half, 1, 0.5) window(order by id)\n",
            "CAST(LAG(`half`, 1, 0.5) OVER (ORDER BY `id` ASC) AS DECIMAL(20, 1)) AS `k`",
            "`k`",
        ),
        (
            "    select:\n        status\n        k = lag(whole, 1, 0.5) window(order by id)\n",
            "LAG(`whole`, 1, 0.5e0) OVER (ORDER BY `id` ASC) AS `k`",
            "`k` + 0",
        ),
        (
            "    select status, k = coalesce(whole + None, whole)\n",
            "COALESCE((`whole` + CAST(NULL AS DOUBLE)), `whole`) AS `k`",
            "`k` + 0",
        ),
        (
            "    select status, k = whole if amount > 1 else amount + None\n",
            "CASE WHEN (`amount` > 1) THEN `whole` "
            "ELSE CAST((`amount` + CAST(NULL AS SIGNED)) AS DOUBLE) END AS `k`",
            "`k` + 0",
        ),
        (
            "    select status, k = half if amount > 1 else amount + None\n",
            "CAST(CASE WHEN (`amount` > 1) THEN `half` "
            "ELSE (`amount` + CAST(NULL AS SIGNED)) END AS DECIMAL(20, 1)) AS `k`",
            "`k`",
        ),
    ],
    ids=[
        "min",
        "max of a DOUBLE",
        "a calculation on a min",
        "spread",
        "max window",
        "min window of a DOUBLE",
        "lag",
        "lag of a DOUBLE",
        "arithmetic on None",
        "an Int NULL beside a Float",
        "an Int NULL beside a Decimal",
    ],
)
def test_mysql_keys_a_column_of_a_relation_by_its_type(
    tmp_path: Path, body: str, column: str, key: str
) -> None:
    """A Decimal has one zero. A Float is a DOUBLE, whose -0.0 and 0.0 were two groups beside
    a VARCHAR(1000) key."""
    result = _emit(
        tmp_path,
        COMPUTED_KEY_SOURCE_PREFIX.replace("postgres.table", "mysql.table").replace(
            "    active: Bool\n", "    active: Bool\n    by_id = unique(id)\n"
        )
        + "table low:\n    from orders\n    select:\n        id\n        amount\n        status\n"
        "        half = amount * 0.5\n        whole = Float(amount)\n"
        f"table ends:\n    from low\n{body}"
        "query keyed:\n    from ends\n    group by k\n"
        "    select n = count_distinct(k, status)\n",
        "mysql",
    )
    assert (result["ok"], result["diagnostics"]) == (True, [])
    sql = " ".join(result["artifacts"][-1]["sql"].split())
    assert f"{column} FROM `low`" in sql
    assert sql.endswith(
        f" COUNT(DISTINCT {key}, `status` COLLATE utf8mb4_0900_bin) AS `n` "
        f"FROM `ends` GROUP BY {key}"
    )


@pytest.mark.parametrize(
    ("test", "expected"),
    [
        (
            "orders.amount in (1, 2)",
            "COALESCE(`orders`.`amount`, `orders`.`amount`) IN (1, 2)",
        ),
        (
            "+orders.amount in (1, 2)",
            "COALESCE((+`orders`.`amount`), (+`orders`.`amount`)) IN (1, 2)",
        ),
        (
            "orders.status not in (o.status, 'x')",
            "COALESCE(`orders`.`status`, `orders`.`status`) COLLATE utf8mb4_0900_bin NOT IN "
            "(`_pietto_value_1`.`status` COLLATE utf8mb4_0900_bin, "
            "'x' COLLATE utf8mb4_0900_bin)",
        ),
        # MySQL reads one option as `=`, may look its own row up and reads no column in the last.
        ("orders.amount in (1,)", "`orders`.`amount` IN (1)"),
        ("o.amount in (1, 2)", "`_pietto_value_1`.`amount` IN (1, 2)"),
        ("orders.amount + 1 in (1, 2)", "(`orders`.`amount` + 1) IN (1, 2)"),
    ],
)
def test_mysql_reads_no_column_of_the_grouped_row_by_an_in_list_within_an_any_key(
    tmp_path: Path, test: str, expected: str
) -> None:
    """MySQL 8.4.12 and 8.4.13.1 can lose the connection where they plan the ranges of the
    relation of the `any` again for each row and find an IN of the grouped row there. The hint
    counts the tests of the grouped row, each of which stands in three EXISTS."""
    hint = mysql_hint(again=not test.startswith("o."))
    any_ = f"any({test} and o.id > orders.tax for o in orders)"
    exists = (
        "EXISTS (SELECT 1 FROM `orders` AS `_pietto_value_1` WHERE "
        f"({expected}) AND (`_pietto_value_1`.`id` > `orders`.`tax`))"
    )
    assert _mysql_grouped(
        tmp_path,
        f"    let k = {any_}\n    group by k\n    select k, n = count()\n    order by k\n",
    ) == (
        f"SELECT {hint} MIN({exists}) AS `k`, COUNT(*) AS `n` "
        f"FROM `orders` AS `orders` GROUP BY {exists} ORDER BY MIN({exists}) ASC"
    )


@pytest.mark.parametrize("function", ["min", "max"])
@pytest.mark.parametrize(
    ("group", "value"),
    [
        (
            " GROUP BY `status` COLLATE utf8mb4_0900_bin",
            "COALESCE(`orders`.`amount`, `orders`.`amount`)",
        ),
        # MySQL needs no temporary table for the one group of all rows.
        ("", "`orders`.`amount`"),
    ],
)
def test_mysql_reads_no_column_of_the_grouped_row_by_an_in_list_within_an_any_of_an_aggregate(
    tmp_path: Path, function: str, group: str, value: str
) -> None:
    """The key is a plain column here: the connection is lost over the argument alone."""
    case = (
        "(CASE WHEN EXISTS (SELECT 1 FROM `orders` AS `_pietto_value_1` WHERE "
        f"({value} IN (1, 2)) AND (`_pietto_value_1`.`id` > `orders`.`tax`)) THEN 1 ELSE 0 END)"
    )
    assert _mysql_grouped(
        tmp_path,
        "    let k = 1 if any(orders.amount in (1, 2) and o.id > orders.tax for o in orders) else 0\n"
        + ("    group by status\n" if group else "")
        + f"    select v = {function}(k)\n",
    ) == (
        f"SELECT {MYSQL_HINT} {function.upper()}({case}) AS `v` FROM `orders` AS `orders`{group}"
    )


def test_mysql_keeps_an_in_list_of_the_row_outside_within_an_any_of_a_where(
    tmp_path: Path,
) -> None:
    """MySQL may make a join of a WHERE and look the row outside up by the IN."""
    any_ = "any(orders.amount in (1, 2) and o.id > orders.tax for o in orders)"
    for tail in ("select id", "group by id\n    select id, n = count()"):
        sql = _mysql_grouped(tmp_path, f"    where {any_}\n    {tail}\n")
        assert (
            "WHERE EXISTS (SELECT 1 FROM `orders` AS `_pietto_value_1` WHERE "
            "(`orders`.`amount` IN (1, 2)) AND (`_pietto_value_1`.`id` > `orders`.`tax`))"
        ) in sql


# Forged-input tests: ported to Rust by the forge-port lanes (owner 2026-12-07), kept until then.
