from __future__ import annotations

import importlib.util
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import cast

import pytest

import _pietto_cli_public as cli_public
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
        assert _tuple_sql(tmp_path, source, dialect) == [
            f"{select} COUNT(DISTINCT {quote}{field_name}{quote}) AS {quote}n{quote}"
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
                "COUNT(DISTINCT `orders`.`status`) AS `unique_statuses`",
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
                "COUNT(DISTINCT `orders`.`status`) AS `unique_statuses`",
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
        "SELECT /*+ SET_VAR(optimizer_switch='derived_merge=on,firstmatch=on') */ COUNT(DISTINCT `status`, `customer_id`) AS `n` FROM `shop`.`orders`"
    ]
    _tuple_sql(
        tmp_path,
        TUPLE_SOURCE.format(target="mysql")
        + "    select:\n        n = count_distinct(status, price)\n",
        "mysql",
    )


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
