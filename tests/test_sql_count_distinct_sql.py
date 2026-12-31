from __future__ import annotations

import importlib.util
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

import _pietto_cli_public as cli_public
import _pietto_sql_emission as probe
import _pietto_sql_emission_public as emission_public
from _pietto_sql_emission_document import MYSQL_HINT


REPO_ROOT = Path(__file__).resolve().parents[1]
GOLDEN_ROOT = REPO_ROOT / "tests" / "fixtures" / "golden"
CHECK_GOLDENS_PATH = REPO_ROOT / "scripts" / "check_goldens.py"

POSTGRES_INPUT = Path("tests/fixtures/phase24/postgres_count_distinct_aggregate.pietto")
MYSQL_INPUT = Path("tests/fixtures/phase24/mysql_count_distinct_aggregate.pietto")
POSTGRES_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/postgres_grouped_count_distinct_aggregate.pietto"
)
MYSQL_GROUPED_INPUT = Path(
    "tests/fixtures/phase24/mysql_grouped_count_distinct_aggregate.pietto"
)
POSTGRES_GOLDEN = "emit_sql_count_distinct_aggregate.sql"
MYSQL_GOLDEN = "emit_mysql_count_distinct_aggregate.sql"
POSTGRES_GROUPED_GOLDEN = "emit_sql_grouped_count_distinct_aggregate.sql"
MYSQL_GROUPED_GOLDEN = "emit_mysql_grouped_count_distinct_aggregate.sql"

COUNT_DISTINCT_SQL_CASES: tuple[
    tuple[Path, str, str, str],
    ...,
] = (
    (POSTGRES_INPUT, POSTGRES_GOLDEN, "postgres", "unique_order_values"),
    (MYSQL_INPUT, MYSQL_GOLDEN, "mysql", "unique_order_values"),
    (
        POSTGRES_GROUPED_INPUT,
        POSTGRES_GROUPED_GOLDEN,
        "postgres",
        "unique_customers_by_status",
    ),
    (
        MYSQL_GROUPED_INPUT,
        MYSQL_GROUPED_GOLDEN,
        "mysql",
        "unique_customers_by_status",
    ),
)
PHASE24_SQL_GOLDENS = {
    POSTGRES_GOLDEN,
    MYSQL_GOLDEN,
    POSTGRES_GROUPED_GOLDEN,
    MYSQL_GROUPED_GOLDEN,
}


@pytest.mark.parametrize(
    ("field_name", "field_type"),
    [
        ("active", "Bool"),
        ("amount", "Int"),
        ("score", "Float | None"),
        ("price", "Decimal(9, 2)"),
        ("status", "Text"),
        ("order_date", "Date | None"),
        ("created_at", "Timestamp"),
        ("customer_id", "UUID"),
    ],
)
def test_direct_renderers_support_count_distinct_field_types(
    field_name: str,
    field_type: str,
    tmp_path: Path,
) -> None:
    for dialect, quote in (("postgres", '"'), ("mysql", "`")):
        source = (
            f"shape Order:\n    {field_name}: {field_type}\n"
            f'source orders: Order = {dialect}.table("orders")\n'
            "table stats:\n    from orders\n    select:\n"
            f"        n = count_distinct({field_name})\n"
        )
        select = f"SELECT {MYSQL_HINT}" if dialect == "mysql" else "SELECT"
        text = dialect == "mysql" and field_type == "Text"
        binary = " COLLATE utf8mb4_0900_bin" if text else ""
        assert _tuple_sql(tmp_path, source, dialect) == [
            f"{select} COUNT(DISTINCT {quote}{field_name}{quote}{binary}) AS {quote}n{quote}"
            f" FROM {quote}orders{quote}"
        ]


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect", "artifact_name"),
    COUNT_DISTINCT_SQL_CASES,
)
def test_direct_backend_count_distinct_sql_matches_reviewed_golden(
    input_path: Path,
    golden_name: str,
    dialect: str,
    artifact_name: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.text.startswith(f"-- {artifact_name}\n")
    assert run.out == _golden_bytes(golden_name)


@pytest.mark.parametrize(
    ("golden_name", "expected_fragments"),
    [
        (
            POSTGRES_GOLDEN,
            (
                'COUNT(DISTINCT "customer_id") AS "unique_customers"',
                'COUNT(DISTINCT "orders"."status") AS "unique_statuses"',
                'FROM "orders" AS "orders"',
            ),
        ),
        (
            MYSQL_GOLDEN,
            (
                "COUNT(DISTINCT `customer_id`) AS `unique_customers`",
                "COUNT(DISTINCT `orders`.`status` COLLATE utf8mb4_0900_bin) AS `unique_statuses`",
                "FROM `orders` AS `orders`",
            ),
        ),
        (
            POSTGRES_GROUPED_GOLDEN,
            (
                'COUNT(DISTINCT "customer_id") AS "unique_customers"',
                'COUNT(DISTINCT "orders"."status") AS "unique_statuses"',
                "GROUP BY",
                '    "status"',
            ),
        ),
        (
            MYSQL_GROUPED_GOLDEN,
            (
                "COUNT(DISTINCT `customer_id`) AS `unique_customers`",
                "COUNT(DISTINCT `orders`.`status` COLLATE utf8mb4_0900_bin) AS `unique_statuses`",
                "GROUP BY",
                "    `status`",
            ),
        ),
    ],
)
def test_count_distinct_goldens_lock_function_and_qualification_shape(
    golden_name: str,
    expected_fragments: tuple[str, ...],
) -> None:
    sql = _golden_text(golden_name)

    for fragment in expected_fragments:
        assert fragment in sql


@pytest.mark.parametrize(
    ("input_path", "golden_name", "dialect"),
    [
        (
            Path("tests/fixtures/phase19/postgres_count_aggregate.pietto"),
            "emit_sql_count_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase19/mysql_count_aggregate.pietto"),
            "emit_mysql_count_aggregate.sql",
            "mysql",
        ),
        (
            Path("tests/fixtures/phase20/postgres_sum_avg_aggregate.pietto"),
            "emit_sql_sum_avg_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase20/mysql_sum_avg_aggregate.pietto"),
            "emit_mysql_sum_avg_aggregate.sql",
            "mysql",
        ),
        (
            Path("tests/fixtures/phase22/postgres_min_max_aggregate.pietto"),
            "emit_sql_min_max_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase22/mysql_min_max_aggregate.pietto"),
            "emit_mysql_min_max_aggregate.sql",
            "mysql",
        ),
        (
            Path("tests/fixtures/phase23/postgres_count_field_aggregate.pietto"),
            "emit_sql_count_field_aggregate.sql",
            "postgres",
        ),
        (
            Path("tests/fixtures/phase23/mysql_count_field_aggregate.pietto"),
            "emit_mysql_count_field_aggregate.sql",
            "mysql",
        ),
    ],
)
def test_existing_aggregate_goldens_remain_byte_stable(
    input_path: Path,
    golden_name: str,
    dialect: str,
) -> None:
    run = cli_public.run("emit-sql", input_path, "--dialect", dialect, cwd=REPO_ROOT)

    assert (run.code, run.err) == (0, b"")
    assert run.out == _golden_bytes(golden_name)


TUPLE_SOURCE = (
    "shape Order:\n    id: Int\n    customer_id: Int\n    status: Text | None\n"
    "    price: Float\n    created_at: Timestamp\n    order_key = unique(id)\n"
    "shape Customer:\n    id: Int\n    name: Text | None\n"
    "    customer_key = unique(id)\n"
    'source orders: Order = {target}.table("shop.orders")\n'
    'source customers: Customer = {target}.table("shop.customers")\n'
    "query q:\n    from orders\n"
)
_TUPLE = (
    'COUNT(DISTINCT CASE WHEN "status" IS NOT NULL AND "price" IS NOT NULL '
    'AND "created_at" IS NOT NULL THEN ROW("status", "price", "created_at") END)'
)


@pytest.mark.parametrize(
    ("body", "expected"),
    [
        (
            "    group by customer_id\n    select:\n        customer_id\n"
            "        n = count_distinct(status, price, created_at)\n"
            "    having n > 1\n",
            f'SELECT "customer_id" AS "customer_id", {_TUPLE} AS "n" '
            'FROM "shop"."orders" GROUP BY "customer_id" '
            f"HAVING {_TUPLE} > 1",
        ),
        (
            "    select:\n        n = count_distinct(status, price, created_at)\n",
            f'SELECT {_TUPLE} AS "n" FROM "shop"."orders"',
        ),
        (
            "    inner join customers on orders.customer_id == customers.id\n"
            "    group by orders.customer_id\n"
            "    select:\n        k = orders.customer_id\n"
            "        n = count_distinct(orders.status, customers.name)\n",
            'SELECT "orders"."customer_id" AS "k", COUNT(DISTINCT CASE WHEN '
            '"orders"."status" IS NOT NULL AND "customers"."name" IS NOT NULL '
            'THEN ROW("orders"."status", "customers"."name") END) AS "n" '
            'FROM "shop"."orders" AS "orders" INNER JOIN "shop"."customers" AS '
            '"customers" ON "orders"."customer_id" = "customers"."id" '
            'GROUP BY "orders"."customer_id"',
        ),
    ],
    ids=["grouped_having", "ungrouped", "joined"],
)
def test_count_distinct_of_several_fields_is_one_postgresql_record(
    body: str, expected: str, tmp_path: Path
) -> None:
    """A row with any NULL field counts nothing, as MySQL COUNT(DISTINCT a, b)
    skips it; PostgreSQL compares the records field by field."""
    source = TUPLE_SOURCE.format(target="postgres") + body

    assert _tuple_sql(tmp_path, source, "postgres") == [expected]


def test_count_distinct_of_several_fields_is_native_on_mysql(tmp_path: Path) -> None:
    """MySQL COUNT(DISTINCT a, b) skips a row with any NULL field and counts
    -0.0 and 0.0 once, as the `cd` differential measured."""
    assert _tuple_sql(
        tmp_path,
        TUPLE_SOURCE.format(target="mysql")
        + "    select:\n        n = count_distinct(status, customer_id)\n",
        "mysql",
    ) == [
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ COUNT(DISTINCT `status` COLLATE utf8mb4_0900_bin, `customer_id`) AS `n` FROM `shop`.`orders`"
    ]
    _tuple_sql(
        tmp_path,
        TUPLE_SOURCE.format(target="mysql")
        + "    select:\n        n = count_distinct(status, price)\n",
        "mysql",
    )


_LATE = """shape Row:
    id: Int
    n: Int | None
    code: Text | None
    row_id = unique(id)
source r: Row = mysql.table("r")
source u: Row = mysql.table("u")
"""


@pytest.mark.parametrize(
    ("value", "counted", "expected"),
    [
        # MySQL computes each of these once, before it knows that it is NULL. Each row has the same one.
        ("1 if any(z.id == 3 for z in u) else None", "k", "LEAST(COUNT({k}), 1)"),
        ("1 if any(z.id == 3 for z in u) else 0", "k", "LEAST(COUNT({k}), 1)"),
        (
            "any(z.id == 3 for z in u)",
            "k, fixed",
            "LEAST(COUNT(`k`), COUNT(`fixed`), 1)",
        ),
        (
            "code if not any(z.id == 3 for z in u) else None",
            "k",
            "{all}",
        ),
        (
            "1 if any(z.id == 3 for z in u) else None",
            "k if k > 0 else None",
            "LEAST(COUNT({k}), 1)",
        ),
        (
            "1 if any(z.id == 3 for z in u) else None",
            "n, k",
            "LEAST(COUNT(`k`), COUNT(DISTINCT `n`, `k`))",
        ),
        (
            '1 if now() < "2020-01-01 00:00:00" else None',
            "k",
            "LEAST(COUNT({k}), 1)",
        ),
        # It folds the null test of a NOT NULL column, which differs by row where the column is not.
        (
            "None if id is None else (1 if any(z.id == 3 for z in u) else None)",
            "k",
            "LEAST(COUNT({k}), {all})",
        ),
        # It knows a constant when it reads the statement, and computes a value of a row for each.
        ("nullif(1, 1)", "k", "{all}"),
        ("1 if any(z.id == r.id for z in u) else None", "k", "{all}"),
        (
            "1 if any(z.id == 3 for z in u) else None",
            "k if id > 2 else None",
            "{all}",
        ),
    ],
)
@pytest.mark.parametrize("through", [False, True], ids=["read", "read twice"])
def test_count_distinct_on_mysql_counts_no_null_of_a_value_computed_once(
    value: str, counted: str, expected: str, through: bool, tmp_path: Path
) -> None:
    """COUNT(DISTINCT x) of a NULL that no row changes is 1 on MySQL 8.4.12 and 8.4.13.1, and with
    `big_tables=on` that of any value that no row changes is the number of the rows."""
    source = _LATE + (
        "table low:\n    from r\n    select:\n        id\n        n\n"
        f"        k = {value}\n        fixed = 5\n"
    )
    if through:
        source += (
            "table mid:\n    from low\n    where id > 1\n"
            "    select:\n        id\n        n\n        k\n        fixed\n"
        )
    source += (
        f"query q:\n    from {'mid' if through else 'low'}\n"
        f"    select:\n        c = count_distinct({counted})\n"
    )
    sql = _tuple_sql(tmp_path, source, "mysql")[-1]
    argument = {
        "k": "`k`",
        "k if k > 0 else None": "(CASE WHEN (`k` > 0) THEN `k` ELSE NULL END)",
        "k if id > 2 else None": "(CASE WHEN (`id` > 2) THEN `k` ELSE NULL END)",
    }.get(counted, "")
    whole = f"COUNT(DISTINCT {argument})"
    if value.startswith("code"):
        whole = "COUNT(DISTINCT `k` COLLATE utf8mb4_0900_bin)"
    assert f" {expected.format(k=argument, all=whole)} AS `c`" in sql


@pytest.mark.parametrize(
    ("reader", "counted", "expected"),
    [
        ("from low", "low.k", "LEAST(COUNT(`low`.`k`), 1)"),
        # One without a match has no value.
        (
            "from r\n    left join low on low.id == r.id",
            "low.k",
            "LEAST(COUNT(`low`.`k`), 1)",
        ),
        (
            "from r\n    left join low on low.id == r.id",
            "low.k, low.j",
            "LEAST(COUNT(`low`.`k`), COUNT(`low`.`j`), "
            "COUNT(DISTINCT `low`.`k`, `low`.`j`))",
        ),
        ("from filled", "filled.z", "COUNT(DISTINCT `filled`.`z`)"),
        # The JOIN keeps each row of `low`.
        ("from kept", "kept.k", "LEAST(COUNT(`kept`.`k`), 1)"),
        (
            "from kept",
            "kept.t, kept.k",
            "LEAST(COUNT(`kept`.`t`), COUNT(`kept`.`k`), 1)",
        ),
        (
            "from low\n    left join u on u.id == low.id",
            "1 if low.j else 2",
            "LEAST(COUNT((CASE WHEN `low`.`j` THEN 1 ELSE 2 END)), 1)",
        ),
        # The JOINs after a FULL JOIN stand in a SELECT of their own.
        (
            "from r\n    let a = u\n    let b = u\n    let c = u\n"
            "    full join a on a.id == r.id\n    inner join b on b.id == r.n\n"
            "    inner join c on c.id == b.id\n    left join low on low.id == c.id",
            "1 if low.j is None else 2",
            "COUNT(DISTINCT (CASE WHEN (`low`.`j` IS NULL) THEN 1 ELSE 2 END))",
        ),
        # MySQL stores the values of this one.
        ("from few", "few.k", "LEAST(COUNT(`few`.`k`), COUNT(DISTINCT `few`.`k`))"),
        # It merges this one if the database declares `n` NOT NULL.
        ("from tested", "tested.k", "LEAST(COUNT(`tested`.`k`), 1)"),
        (
            "from tested",
            "tested.j",
            "LEAST(COUNT(`tested`.`j`), COUNT(DISTINCT `tested`.`j`))",
        ),
    ],
)
def test_a_file_counts_what_an_outer_join_or_a_limit_makes_a_column(
    reader: str, counted: str, expected: str, tmp_path: Path
) -> None:
    source = _LATE + (
        "table low:\n    from r\n    select:\n        id\n"
        "        k = 1 if any(z.id == 3 for z in u) else None\n"
        "        j = any(z.id == 4 for z in u)\n"
        "table filled:\n    from r\n    left join low on low.id == r.id\n"
        "    select:\n        r.id\n        z = coalesce(low.j, False)\n"
        "table kept:\n    from low\n    left join u on u.id == low.id\n"
        "    select:\n        low.id\n        low.k\n        t = 1 if low.j else 2\n"
        "table few:\n    from low\n    select:\n        id\n        k\n"
        "    order by id\n    limit 9\n"
        "table tested:\n    from r\n    select:\n        id\n"
        "        k = 1 if any(z.id == 3 for z in u) else None\n"
        "        j = None if n is None else any(z.id == 4 for z in u)\n"
        f"query q:\n    {reader}\n    select:\n        c = count_distinct({counted})\n"
    )
    sql = _tuple_sql(tmp_path, source, "mysql")[-1]
    assert f" {expected} AS `c`" in sql


@pytest.mark.parametrize(
    ("entry", "body", "arguments", "expected"),
    [
        (
            "table low:\n    from rows\n    select:\n        id\n"
            "        k = 1 if any(z.id == 3 for z in rows) else None\n"
            "query result:",
            "    from low\n    select:\n        c = count_distinct(k)\n",
            [],
            "LEAST(COUNT(`s1`.`c1`), 1)",
        ),
        (
            "table low:\n    from rows\n    select:\n        id\n"
            "        k = any(z.id == 3 for z in rows)\n"
            "        j = any(z.id == 4 for z in rows)\n"
            "query result:",
            "    from low\n    select:\n        c = count_distinct(k, j)\n",
            [],
            "LEAST(COUNT(`s1`.`c1`), COUNT(`s1`.`c2`), 1)",
        ),
        # A row of `low` without a match has False, and MySQL stores the rows under a LIMIT.
        (
            "table low:\n    from rows\n    select:\n        id\n"
            "        k = any(z.id == 3 for z in rows)\n"
            "table filled:\n    from rows\n    left join low on low.id == rows.id\n"
            "    select:\n        k = coalesce(low.k, False)\n"
            "query result:",
            "    from filled\n    select:\n        c = count_distinct(k)\n",
            [],
            "SELECT COUNT(DISTINCT `s3`.`c0`)",
        ),
        (
            "table low:\n    from rows\n    select:\n        id\n"
            "        k = any(z.id == 3 for z in rows)\n    order by id\n    limit 9\n"
            "query result:",
            "    from low\n    select:\n        c = count_distinct(k)\n",
            [],
            "SELECT COUNT(DISTINCT `s1`.`c1`)",
        ),
        (
            "table low:\n    from rows\n    select:\n        id\n"
            "        k = 1 if any(z.id == rows.id for z in rows) else None\n"
            "query result:",
            "    from low\n    select:\n        c = count_distinct(k)\n",
            [],
            "SELECT COUNT(DISTINCT `s1`.`c1`)",
        ),
        (
            "query result(given: Int | None):",
            "    let low:\n        from rows\n        select:\n            id\n"
            "            k = given\n"
            "    from low\n    select:\n        c = count_distinct(k, id)\n",
            ["given"],
            "LEAST(COUNT(`s1`.`c1`), COUNT(DISTINCT `s1`.`c1`, `s1`.`c0`))",
        ),
        (
            "table low:\n    from rows\n    select:\n        id\n"
            '        k = 1 if now() < "2020-01-01 00:00:00" else None\n'
            "query result:",
            "    from low\n    select:\n        c = count_distinct(k)\n",
            [],
            "LEAST(COUNT(`s1`.`c1`), 1)",
        ),
        (
            "table low:\n    from rows\n    select:\n        id\n"
            "        k = (1 if any(z.id == 3 for z in rows) else None) if id is not None else None\n"
            "query result:",
            "    from low\n    select:\n        c = count_distinct(k)\n",
            [],
            "LEAST(COUNT(`s1`.`c1`), COUNT(DISTINCT `s1`.`c1`))",
        ),
        # The `let` reads the row outside by the one value that it captures.
        (
            "table low:\n    from rows\n    select:\n        id\n        one = 400\n"
            "table kept:\n    let q:\n        capture low\n        from rows\n"
            "        where rows.id == low.one\n        select:\n            found = id\n"
            "    from low\n    select:\n        id\n        k = 1 if exists q else None\n"
            "query result:",
            "    from kept\n    select:\n        c = count_distinct(k)\n",
            [],
            "LEAST(COUNT(",
        ),
        # Each writing of a bound value is one of its own.
        (
            "query result(given: Int | None):",
            "    from rows\n    select:\n"
            "        c = count_distinct(id if id > given else None)\n",
            ["given", "given"],
            "LEAST(COUNT((CASE WHEN (`s0`.`id` > CAST(? AS SIGNED)) THEN `s0`.`id` "
            "ELSE NULL END)), COUNT(DISTINCT (CASE WHEN (`s0`.`id` > CAST(? AS SIGNED)) "
            "THEN `s0`.`id` ELSE NULL END)))",
        ),
    ],
    ids=[
        "any",
        "two values",
        "left join",
        "limit",
        "correlated any",
        "parameter",
        "now",
        "null test",
        "let",
        "argument with a parameter",
    ],
)
def test_a_mysql_project_counts_no_null_of_a_value_computed_once(
    entry: str, body: str, arguments: list[str], expected: str, tmp_path: Path
) -> None:
    """The replay reads from the SQL alone which arguments need the COUNT before."""
    protocol = {
        "key": "parameter_protocol",
        "scope": "statement",
        "value": "mysql_prepared",
    }
    _, data = probe.temporal_case(
        tmp_path, "mysql", body, entry=entry, environment=[protocol]
    )
    document = emission_public.decode_public(data)
    assert document["status"] == "VERIFIED", document["blockers"]
    assert expected in document["sql"]
    assert [
        document["parameters"][use["owner"]["parameter"]]["name"]
        for use in document["parameter_uses"]
        if use.get("owner", {}).get("kind") == "parameter"
    ] == arguments


def _tuple_sql(directory: Path, source: str, dialect: str) -> list[str]:
    run = cli_public.emit_sql(directory, source, dialect, "--format", "json")
    assert (run.code, run.json["diagnostics"]) == (0, []), run.out
    return [" ".join(item["sql"].split()) for item in run.json["artifacts"]]


def test_phase24_count_distinct_goldens_are_registered_and_audited() -> None:
    goldens = _check_goldens()
    sql_fixtures = cast(frozenset[str], getattr(goldens, "SQL_FIXTURES"))
    fixture_inputs = cast(
        dict[str, tuple[str, ...]],
        getattr(goldens, "FIXTURE_INPUTS"),
    )
    reference_tests = cast(tuple[Path, ...], getattr(goldens, "REFERENCE_TESTS"))
    audit = cast(Callable[[Path], tuple[str, ...]], getattr(goldens, "audit"))

    assert PHASE24_SQL_GOLDENS <= sql_fixtures
    assert fixture_inputs[POSTGRES_GOLDEN] == (POSTGRES_INPUT.as_posix(),)
    assert fixture_inputs[MYSQL_GOLDEN] == (MYSQL_INPUT.as_posix(),)
    assert fixture_inputs[POSTGRES_GROUPED_GOLDEN] == (
        POSTGRES_GROUPED_INPUT.as_posix(),
    )
    assert fixture_inputs[MYSQL_GROUPED_GOLDEN] == (MYSQL_GROUPED_INPUT.as_posix(),)
    assert Path("tests/test_sql_count_distinct_sql.py") in reference_tests
    assert audit(REPO_ROOT) == ()


def _check_goldens() -> ModuleType:
    spec = importlib.util.spec_from_file_location(
        "pietto_phase24_check_goldens",
        CHECK_GOLDENS_PATH,
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _golden_text(name: str) -> str:
    return (GOLDEN_ROOT / name).read_text(encoding="utf-8")


def _golden_bytes(name: str) -> bytes:
    return (GOLDEN_ROOT / name).read_bytes()
