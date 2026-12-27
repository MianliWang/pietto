from __future__ import annotations

import pytest

from _pietto_sql_mysql_case import mysql_lower
from _pietto_semantic_public import (
    Checked,
    check,
    checked,
    output_types,
    relation,
    run,
    sql,
)

from _pietto_sql_aggregate_results import MATRIX_SHAPE

NON_NULL = "non_null"
NULLABLE = "nullable"

NO_GROUP_PROJECTIONS = (
    "        total = count()\n"
    "        count_status = count(status)\n"
    "        count_raw = count(raw)\n"
    "        count_payload = count(payload)\n"
    "        count_customer = count(customer_id)\n"
    "        known_amount_expr = count(amount + tax)\n"
    "        known_amount_literal_expr = count(amount + 1)\n"
    "        known_decimal_int_expr = count(price + amount)\n"
    "        known_status_expr = count(lower(trim(status)))\n"
    "        unique_status = count_distinct(status)\n"
    "        unique_customer = count_distinct(customer_id)\n"
    "        unique_normalized = count_distinct(lower(trim(status)))\n"
    "        total_amount = sum(amount)\n"
    "        total_score = sum(score)\n"
    "        total_price = sum(price)\n"
    "        average_amount = avg(amount)\n"
    "        average_score = avg(score)\n"
    "        average_price = avg(price)\n"
    "        total_expr = sum(amount + tax)\n"
    "        total_literal_expr = sum(amount + 1)\n"
    "        average_expr = avg(score * weight)\n"
    "        average_literal_expr = avg(score + 1.5)\n"
    "        decimal_total_expr = sum(price + discount)\n"
    "        decimal_average_expr = avg(price - discount)\n"
    "        decimal_int_total_expr = sum(price + amount)\n"
    "        decimal_int_average_expr = avg(price - amount)\n"
    "        smallest_amount = min(amount)\n"
    "        smallest_score = min(score)\n"
    "        smallest_price = min(price)\n"
    "        first_order_date = min(order_date)\n"
    "        first_created_at = min(created_at)\n"
    "        largest_amount = max(amount)\n"
    "        largest_score = max(score)\n"
    "        largest_price = max(price)\n"
    "        latest_order_date = max(order_date)\n"
    "        latest_created_at = max(created_at)\n"
)

NO_GROUP_ROW_SCHEMA = (
    ("total", "Int", NON_NULL),
    ("count_status", "Int", NON_NULL),
    ("count_raw", "Int", NON_NULL),
    ("count_payload", "Int", NON_NULL),
    ("count_customer", "Int", NON_NULL),
    ("known_amount_expr", "Int", NON_NULL),
    ("known_amount_literal_expr", "Int", NON_NULL),
    ("known_decimal_int_expr", "Int", NON_NULL),
    ("known_status_expr", "Int", NON_NULL),
    ("unique_status", "Int", NON_NULL),
    ("unique_customer", "Int", NON_NULL),
    ("unique_normalized", "Int", NON_NULL),
    ("total_amount", "Int", NON_NULL),
    ("total_score", "Float", NON_NULL),
    ("total_price", "Decimal", NON_NULL),
    ("average_amount", "Float", NULLABLE),
    ("average_score", "Float", NULLABLE),
    ("average_price", "Decimal", NULLABLE),
    ("total_expr", "Int", NON_NULL),
    ("total_literal_expr", "Int", NON_NULL),
    ("average_expr", "Float", NULLABLE),
    ("average_literal_expr", "Float", NULLABLE),
    ("decimal_total_expr", "Decimal", NON_NULL),
    ("decimal_average_expr", "Decimal", NULLABLE),
    ("decimal_int_total_expr", "Decimal", NON_NULL),
    ("decimal_int_average_expr", "Decimal", NULLABLE),
    ("smallest_amount", "Int", NULLABLE),
    ("smallest_score", "Float", NULLABLE),
    ("smallest_price", "Decimal", NULLABLE),
    ("first_order_date", "Date", NULLABLE),
    ("first_created_at", "Timestamp", NULLABLE),
    ("largest_amount", "Int", NULLABLE),
    ("largest_score", "Float", NULLABLE),
    ("largest_price", "Decimal", NULLABLE),
    ("latest_order_date", "Date", NULLABLE),
    ("latest_created_at", "Timestamp", NULLABLE),
)

GROUPED_PROJECTIONS = (
    "        status\n"
    "        total = count()\n"
    "        count_customer = count(customer_id)\n"
    "        known_amount_expr = count(amount + tax)\n"
    "        known_decimal_int_expr = count(price + amount)\n"
    "        unique_normalized = count_distinct(lower(trim(status)))\n"
    "        total_amount = sum(amount)\n"
    "        total_literal_expr = sum(amount + 1)\n"
    "        average_expr = avg(score * weight)\n"
    "        decimal_average_expr = avg(price - discount)\n"
    "        decimal_int_total_expr = sum(price + amount)\n"
    "        smallest_price = min(price)\n"
    "        latest_created_at = max(created_at)\n"
)

GROUPED_ROW_SCHEMA = (
    ("status", "Text", NON_NULL),
    ("total", "Int", NON_NULL),
    ("count_customer", "Int", NON_NULL),
    ("known_amount_expr", "Int", NON_NULL),
    ("known_decimal_int_expr", "Int", NON_NULL),
    ("unique_normalized", "Int", NON_NULL),
    ("total_amount", "Int", NON_NULL),
    ("total_literal_expr", "Int", NON_NULL),
    ("average_expr", "Float", NULLABLE),
    ("decimal_average_expr", "Decimal", NULLABLE),
    ("decimal_int_total_expr", "Decimal", NON_NULL),
    ("smallest_price", "Decimal", NULLABLE),
    ("latest_created_at", "Timestamp", NULLABLE),
)

# Each aggregate output: its function, argument count and field leaves in order.
AGGREGATES = {
    "total": ("count", 0, ()),
    "count_status": ("count", 1, ("status",)),
    "count_raw": ("count", 1, ("raw",)),
    "count_payload": ("count", 1, ("payload",)),
    "count_customer": ("count", 1, ("customer_id",)),
    "known_amount_expr": ("count", 1, ("amount", "tax")),
    "known_amount_literal_expr": ("count", 1, ("amount",)),
    "known_decimal_int_expr": ("count", 1, ("price", "amount")),
    "known_status_expr": ("count", 1, ("status",)),
    "unique_status": ("count_distinct", 1, ("status",)),
    "unique_customer": ("count_distinct", 1, ("customer_id",)),
    "unique_normalized": ("count_distinct", 1, ("status",)),
    "total_amount": ("sum", 1, ("amount",)),
    "total_score": ("sum", 1, ("score",)),
    "total_price": ("sum", 1, ("price",)),
    "average_amount": ("avg", 1, ("amount",)),
    "average_score": ("avg", 1, ("score",)),
    "average_price": ("avg", 1, ("price",)),
    "total_expr": ("sum", 1, ("amount", "tax")),
    "total_literal_expr": ("sum", 1, ("amount",)),
    "average_expr": ("avg", 1, ("score", "weight")),
    "average_literal_expr": ("avg", 1, ("score",)),
    "decimal_total_expr": ("sum", 1, ("price", "discount")),
    "decimal_average_expr": ("avg", 1, ("price", "discount")),
    "decimal_int_total_expr": ("sum", 1, ("price", "amount")),
    "decimal_int_average_expr": ("avg", 1, ("price", "amount")),
    "smallest_amount": ("min", 1, ("amount",)),
    "smallest_score": ("min", 1, ("score",)),
    "smallest_price": ("min", 1, ("price",)),
    "first_order_date": ("min", 1, ("order_date",)),
    "first_created_at": ("min", 1, ("created_at",)),
    "largest_amount": ("max", 1, ("amount",)),
    "largest_score": ("max", 1, ("score",)),
    "largest_price": ("max", 1, ("price",)),
    "latest_order_date": ("max", 1, ("order_date",)),
    "latest_created_at": ("max", 1, ("created_at",)),
}

# One field per argument type of the aggregate result matrix.
TYPE_FIELDS = {
    "Bool": "flag",
    "Int": "whole",
    "Float": "ratio",
    "Decimal": "money",
    "Text": "label",
    "Date": "day",
    "Timestamp": "moment",
    "Bytes": "blob",
    "Json": "doc",
    "UUID": "ident",
    "Any": "anything",
    "Status": "state",
}
TYPE_SHAPE = (
    "enum Status:\n"
    "    active\n"
    "    paused\n"
    "shape Typed:\n"
    + "".join(
        f"    {field}: {'Any | None' if name == 'Any' else name}\n"
        for name, field in TYPE_FIELDS.items()
    )
    + 'source typed: Typed = postgres.table("typed")\n'
)


def _typed_source(*projections: str) -> str:
    return (
        TYPE_SHAPE
        + "table typed_stats:\n"
        + "    from typed\n"
        + "    select:\n"
        + "".join(f"        {projection}\n" for projection in projections)
    )


def _call(function: str, argument: str | None) -> str:
    return f"{function}({'' if argument is None else TYPE_FIELDS[argument]})"


def test_semantic_aggregate_result_typeclass_adjacent_matrix_is_locked() -> None:
    accepted = (
        ("count", None, "Int", NON_NULL),
        ("count", "Bool", "Int", NON_NULL),
        ("count", "Int", "Int", NON_NULL),
        ("count", "Float", "Int", NON_NULL),
        ("count", "Decimal", "Int", NON_NULL),
        ("count", "Text", "Int", NON_NULL),
        ("count", "Date", "Int", NON_NULL),
        ("count", "Timestamp", "Int", NON_NULL),
        ("count", "Bytes", "Int", NON_NULL),
        ("count", "Json", "Int", NON_NULL),
        ("count", "UUID", "Int", NON_NULL),
        ("count_distinct", "Bool", "Int", NON_NULL),
        ("count_distinct", "Int", "Int", NON_NULL),
        ("count_distinct", "Float", "Int", NON_NULL),
        ("count_distinct", "Decimal", "Int", NON_NULL),
        ("count_distinct", "Text", "Int", NON_NULL),
        ("count_distinct", "Date", "Int", NON_NULL),
        ("count_distinct", "Timestamp", "Int", NON_NULL),
        ("count_distinct", "UUID", "Int", NON_NULL),
        ("sum", "Int", "Int", NON_NULL),
        ("sum", "Float", "Float", NON_NULL),
        ("sum", "Decimal", "Decimal", NON_NULL),
        ("avg", "Int", "Float", NULLABLE),
        ("avg", "Float", "Float", NULLABLE),
        ("avg", "Decimal", "Decimal", NULLABLE),
        ("min", "Int", "Int", NULLABLE),
        ("min", "Float", "Float", NULLABLE),
        ("min", "Decimal", "Decimal", NULLABLE),
        ("min", "Date", "Date", NULLABLE),
        ("min", "Timestamp", "Timestamp", NULLABLE),
        ("max", "Int", "Int", NULLABLE),
        ("max", "Float", "Float", NULLABLE),
        ("max", "Decimal", "Decimal", NULLABLE),
        ("max", "Date", "Date", NULLABLE),
        ("max", "Timestamp", "Timestamp", NULLABLE),
    )
    source = _typed_source(
        *(
            f"v{index} = {_call(function, argument)}"
            for index, (function, argument, _, _) in enumerate(accepted)
        )
    )
    # count of a Bool warns that False counts too, and avg of a bare Decimal that targets differ.
    assert [item.code for item in check(source)] == ["PIE-S2388", "PIE-S2114"]
    assert output_types(source) == {
        f"v{index}": (name, nullability)
        for index, (_, _, name, nullability) in enumerate(accepted)
    }

    # The semantic crate exercises the full refusal matrix. Keep the CLI
    # diagnostic and the source range for each distinct cause here.
    for expression, code, column, end in (
        ("avg()", "PIE-S2309", 17, 22),
        ("sum(label)", "PIE-S2314", 17, 27),
        ("count(missing)", "PIE-S2102", 23, 30),
    ):
        (error,) = checked(_typed_source(f"value = {expression}")).diagnostics
        assert (error.severity, error.code) == ("error", code)
        loc = error.location
        assert loc is not None
        assert (loc.line, loc.column, loc.end_line, loc.end_column) == (
            21,
            column,
            21,
            end,
        )


def test_no_group_aggregate_typeclass_matrix_semantic_ir_and_sql_are_locked() -> None:
    _assert_aggregate_matrix(
        _matrix_source("postgres.table", grouped=False), NO_GROUP_ROW_SCHEMA
    )

    for connector, dialect, expected_fragments in (
        (
            "postgres.table",
            "postgres",
            (
                'COUNT(*) AS "total"',
                'COUNT("raw") AS "count_raw"',
                'COUNT("payload") AS "count_payload"',
                'COUNT((CAST("amount" AS bigint) + "tax")) AS "known_amount_expr"',
                'COUNT(("price" + "amount")) AS "known_decimal_int_expr"',
                'COUNT(DISTINCT lower(trim("status"))) AS "unique_normalized"',
                'COALESCE(SUM("price"), 0) AS "total_price"',
                'AVG("price") AS "average_price"',
                'COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + 1) AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total_literal_expr"',
                'AVG(("price" - "discount")) AS "decimal_average_expr"',
                'COALESCE(SUM(("price" + "amount")), 0) AS "decimal_int_total_expr"',
                'MIN("created_at") AS "first_created_at"',
                'MAX("order_date") AS "latest_order_date"',
            ),
        ),
        (
            "mysql.table",
            "mysql",
            (
                "COUNT(*) AS `total`",
                "COUNT(`raw`) AS `count_raw`",
                "COUNT(`payload`) AS `count_payload`",
                "COUNT((`amount` + `tax`)) AS `known_amount_expr`",
                "COUNT((`price` + `amount`)) AS `known_decimal_int_expr`",
                f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) AS `unique_normalized`",
                "COALESCE(SUM(`price`), 0) AS `total_price`",
                "AVG(`price`) AS `average_price`",
                "COALESCE(SUM((`amount` + 1)), 0) AS `total_literal_expr`",
                "AVG((`price` - `discount`)) AS `decimal_average_expr`",
                "COALESCE(SUM((`price` + `amount`)), 0) AS `decimal_int_total_expr`",
                "MIN(`created_at`) AS `first_created_at`",
                "MAX(`order_date`) AS `latest_order_date`",
            ),
        ),
    ):
        (text,) = sql(_matrix_source(connector, grouped=False), dialect).values()
        for fragment in expected_fragments:
            assert fragment in text


def test_grouped_aggregate_typeclass_matrix_semantic_and_ir_are_locked() -> None:
    source = _matrix_source("postgres.table", grouped=True)
    _assert_aggregate_matrix(source, GROUPED_ROW_SCHEMA)
    (text,) = sql(source).values()
    assert text.endswith('GROUP BY\n    "status"')


@pytest.mark.parametrize(
    ("projection", "expected_code"),
    [
        ("value = count(1)", "PIE-S2315"),
        ("value = sum(1)", "PIE-S2315"),
        ("value = avg(1)", "PIE-S2315"),
        ("value = count_distinct(1)", "PIE-S2315"),
        ("value = count_distinct(raw)", "PIE-S2314"),
        ("value = count_distinct(payload)", "PIE-S2314"),
        ("value = count_distinct(anything)", "PIE-S2314"),
        ("value = count_distinct(enum_status)", "PIE-S2314"),
        ("value = min(status)", "PIE-S2314"),
        ("value = max(active)", "PIE-S2314"),
        ("value = min(customer_id)", "PIE-S2314"),
        ("value = max(raw)", "PIE-S2314"),
        ("value = min(payload)", "PIE-S2314"),
        ("value = max(anything)", "PIE-S2314"),
        ("value = min(enum_status)", "PIE-S2314"),
        ("value = sum(price + score)", "PIE-S2315"),
    ],
)
def test_fail_closed_aggregate_typeclass_boundaries_are_locked(
    projection: str,
    expected_code: str,
) -> None:
    result = checked(
        MATRIX_SHAPE
        + 'source orders: Order = postgres.table("orders")\n'
        + "table aggregate_stats:\n"
        + "    from orders\n"
        + "    select:\n"
        + f"        {projection}\n"
    )

    assert expected_code in _error_codes(result)


@pytest.mark.parametrize("function", ("sum", "avg"))
def test_decimal_product_aggregate_arguments_are_semantically_admitted(
    function: str,
) -> None:
    source = (
        MATRIX_SHAPE
        + 'source orders: Order = postgres.table("orders")\n'
        + "table aggregate_stats:\n"
        + "    from orders\n"
        + "    select:\n"
        + f"        value = {function}(price * discount)\n"
    )

    assert _error_codes(checked(source)) == []
    nullability = NON_NULL if function == "sum" else NULLABLE
    assert output_types(source) == {"value": ("Decimal", nullability)}


def test_projection_alias_type_alias_and_row_let_boundaries() -> None:
    projection_alias = checked(
        MATRIX_SHAPE
        + 'source orders: Order = postgres.table("orders")\n'
        + "table aggregate_stats:\n"
        + "    from orders\n"
        + "    select:\n"
        + "        subtotal = amount + tax\n"
        + "        value = sum(subtotal)\n"
    )
    assert "PIE-S2102" in _error_codes(projection_alias)

    let_source = (
        MATRIX_SHAPE
        + 'source orders: Order = postgres.table("orders")\n'
        + "query aggregate_stats:\n"
        + "    from orders\n"
        + "    let gross = amount + tax\n"
        + "    select:\n"
        + "        value = sum(gross)\n"
    )
    assert _error_codes(checked(let_source)) == []
    assert output_types(let_source) == {"value": ("Int", NON_NULL)}

    type_alias_source = (
        "type Money = Decimal(12, 2)\n"
        "shape Order:\n"
        "    money: Money\n"
        'source orders: Order = postgres.table("orders")\n'
        "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        value = sum(money)\n"
    )

    # A type alias argument aggregates as the type it expands to.
    assert check(type_alias_source) == ()
    assert output_types(type_alias_source) == {"value": ("Decimal", NON_NULL)}


# Every aliased field below, alias chain included, aggregates exactly as its base
# type does; `status` stays Text for the lower/trim chain.
ALIAS_TYPES = (
    "type Flag = Bool\n"
    "type Count = Int\n"
    "type Ratio = Float\n"
    "type Money = Decimal\n"
    "type Cash = Money\n"
    "type Day = Date\n"
    "type Moment = Timestamp\n"
    "type Ident = UUID\n"
)
ALIAS_FIELDS = (
    ("    active: Bool\n", "    active: Flag\n"),
    ("    amount: Int\n", "    amount: Count\n"),
    ("    tax: Int\n", "    tax: Count\n"),
    ("    score: Float\n", "    score: Ratio\n"),
    ("    weight: Float\n", "    weight: Ratio\n"),
    ("    price: Decimal\n", "    price: Money\n"),
    ("    discount: Decimal\n", "    discount: Cash\n"),
    ("    order_date: Date | None\n", "    order_date: Day | None\n"),
    ("    created_at: Timestamp\n", "    created_at: Moment\n"),
    ("    customer_id: UUID\n", "    customer_id: Ident\n"),
)


def _aliased(source: str) -> str:
    for base, alias in ALIAS_FIELDS:
        assert source.count(base) == 1
        source = source.replace(base, alias)
    return ALIAS_TYPES + source


@pytest.mark.parametrize(
    ("grouped", "expected_schema"),
    [(False, NO_GROUP_ROW_SCHEMA), (True, GROUPED_ROW_SCHEMA)],
    ids=("no-group", "grouped"),
)
def test_type_alias_aggregate_arguments_read_as_their_base_type(
    grouped: bool,
    expected_schema: tuple[tuple[str, str, str], ...],
) -> None:
    # min/max of an alias give the base type, not the alias.
    _assert_aggregate_matrix(
        _aliased(_matrix_source("postgres.table", grouped=grouped)), expected_schema
    )

    for connector, dialect in (
        ("postgres.table", "postgres"),
        ("mysql.table", "mysql"),
    ):
        base = sql(_matrix_source(connector, grouped=grouped), dialect)
        aliased = sql(_aliased(_matrix_source(connector, grouped=grouped)), dialect)
        assert aliased == base


def test_aggregate_alias_arguments_keep_their_base_type_boundaries() -> None:
    # An alias of Any counts as Any, which count refuses; an alias of Json or
    # Bytes counts as before, and refusals name the alias as written.
    diagnostics = check(
        "type Whatever = Any\n"
        "type Doc = Json\n"
        "type Blob = Bytes\n"
        "shape Order:\n"
        "    anything: Whatever\n"
        "    payload: Doc\n"
        "    raw: Blob\n"
        'source orders: Order = postgres.table("orders")\n'
        "table counted:\n"
        "    from orders\n"
        "    select:\n"
        "        any_count = count(anything)\n"
        "        payload_count = count(payload)\n"
        "        raw_count = count(raw)\n"
        "        unique_raw = count_distinct(raw)\n"
        "        top_payload = max(payload)\n"
    )

    assert [
        (
            diagnostic.code,
            diagnostic.message,
            diagnostic.located.line,
            diagnostic.located.column,
        )
        for diagnostic in diagnostics
    ] == [
        (
            "PIE-S2314",
            "Aggregate function count expects concrete non-Any field argument, "
            "got Whatever (Any)",
            12,
            21,
        ),
        (
            "PIE-S2314",
            "Aggregate function count_distinct expects Bool, Int, Float, Decimal, "
            "Text, Date, Timestamp, Duration, Instant, or UUID field argument, got Blob (Bytes)",
            15,
            22,
        ),
        (
            "PIE-S2314",
            "Aggregate function max expects Int, Float, Decimal, Date, Timestamp, "
            "Duration, or Instant field argument, got Doc (Json)",
            16,
            23,
        ),
    ]


def test_decimal_precision_scale_aggregates_remain_logical_non_public_decimal() -> None:
    source = (
        "shape Order:\n"
        "    amount: Decimal(12, 2)\n"
        "    tax: Decimal(12, 2)\n"
        'source orders: Order = postgres.table("orders")\n'
        "table decimal_stats:\n"
        "    from orders\n"
        "    select:\n"
        "        total = sum(amount)\n"
        "        average = avg(amount - tax)\n"
        "        smallest = min(amount)\n"
        "        largest = max(amount)\n"
        "        known_values = count(amount + tax)\n"
        "        unique_values = count_distinct(amount)\n"
    )
    assert check(source) == ()
    assert output_types(source) == {
        "total": ("Decimal", NON_NULL),
        "average": ("Decimal", NULLABLE),
        "smallest": ("Decimal", NULLABLE),
        "largest": ("Decimal", NULLABLE),
        "known_values": ("Int", NON_NULL),
        "unique_values": ("Int", NON_NULL),
    }

    lowered_sql = "\n".join(sql(source).values())
    for forbidden in ("DECIMAL(", "NUMERIC(", "precision", "scale"):
        assert forbidden not in lowered_sql


RESULT_MATRIX_SHAPE = (
    "shape Order:\n"
    "    status: Text\n"
    "    region: Text\n"
    "    active: Bool\n"
    "    amount: Int\n"
    "    tax: Int\n"
    "    score: Float\n"
    "    weight: Float\n"
    "    price: Decimal\n"
    "    discount: Decimal\n"
    "    order_date: Date | None\n"
    "    created_at: Timestamp\n"
    "    raw: Bytes\n"
    "    payload: Json\n"
    "    customer_id: UUID\n"
    "    anything: Any | None\n"
)


RESULT_NO_GROUP_PROJECTIONS = (
    "        total = count()\n"
    "        count_status = count(status)\n"
    "        count_raw = count(raw)\n"
    "        count_payload = count(payload)\n"
    "        count_customer = count(customer_id)\n"
    "        unique_status = count_distinct(status)\n"
    "        unique_customer = count_distinct(customer_id)\n"
    "        unique_normalized = count_distinct(lower(trim(status)))\n"
    "        total_amount = sum(amount)\n"
    "        total_score = sum(score)\n"
    "        total_price = sum(price)\n"
    "        average_amount = avg(amount)\n"
    "        average_score = avg(score)\n"
    "        average_price = avg(price)\n"
    "        smallest_amount = min(amount)\n"
    "        smallest_score = min(score)\n"
    "        smallest_price = min(price)\n"
    "        first_order_date = min(order_date)\n"
    "        first_created_at = min(created_at)\n"
    "        largest_amount = max(amount)\n"
    "        largest_score = max(score)\n"
    "        largest_price = max(price)\n"
    "        latest_order_date = max(order_date)\n"
    "        latest_created_at = max(created_at)\n"
    "        total_expr = sum(amount + tax)\n"
    "        average_expr = avg(score * weight)\n"
    "        decimal_total_expr = sum(price + discount)\n"
    "        decimal_average_expr = avg(price - discount)\n"
)


RESULT_NO_GROUP_ROW_SCHEMA = (
    ("total", "Int", NON_NULL),
    ("count_status", "Int", NON_NULL),
    ("count_raw", "Int", NON_NULL),
    ("count_payload", "Int", NON_NULL),
    ("count_customer", "Int", NON_NULL),
    ("unique_status", "Int", NON_NULL),
    ("unique_customer", "Int", NON_NULL),
    ("unique_normalized", "Int", NON_NULL),
    ("total_amount", "Int", NON_NULL),
    ("total_score", "Float", NON_NULL),
    ("total_price", "Decimal", NON_NULL),
    ("average_amount", "Float", NULLABLE),
    ("average_score", "Float", NULLABLE),
    ("average_price", "Decimal", NULLABLE),
    ("smallest_amount", "Int", NULLABLE),
    ("smallest_score", "Float", NULLABLE),
    ("smallest_price", "Decimal", NULLABLE),
    ("first_order_date", "Date", NULLABLE),
    ("first_created_at", "Timestamp", NULLABLE),
    ("largest_amount", "Int", NULLABLE),
    ("largest_score", "Float", NULLABLE),
    ("largest_price", "Decimal", NULLABLE),
    ("latest_order_date", "Date", NULLABLE),
    ("latest_created_at", "Timestamp", NULLABLE),
    ("total_expr", "Int", NON_NULL),
    ("average_expr", "Float", NULLABLE),
    ("decimal_total_expr", "Decimal", NON_NULL),
    ("decimal_average_expr", "Decimal", NULLABLE),
)


RESULT_GROUPED_PROJECTIONS = (
    "        status\n"
    "        total = count()\n"
    "        count_customer = count(customer_id)\n"
    "        unique_customer = count_distinct(customer_id)\n"
    "        total_amount = sum(amount)\n"
    "        average_score = avg(score)\n"
    "        smallest_price = min(price)\n"
    "        latest_created_at = max(created_at)\n"
    "        total_expr = sum(amount + tax)\n"
    "        decimal_average_expr = avg(price - discount)\n"
)


RESULT_GROUPED_ROW_SCHEMA = (
    ("status", "Text", NON_NULL),
    ("total", "Int", NON_NULL),
    ("count_customer", "Int", NON_NULL),
    ("unique_customer", "Int", NON_NULL),
    ("total_amount", "Int", NON_NULL),
    ("average_score", "Float", NULLABLE),
    ("smallest_price", "Decimal", NULLABLE),
    ("latest_created_at", "Timestamp", NULLABLE),
    ("total_expr", "Int", NON_NULL),
    ("decimal_average_expr", "Decimal", NULLABLE),
)


def test_no_group_semantic_row_schema_matrix_is_locked() -> None:
    source = _result_matrix_source("postgres.table", grouped=False)

    assert _error_codes(checked(source)) == []
    assert list(output_types(source).items()) == [
        (name, (type_name, nullability))
        for name, type_name, nullability in RESULT_NO_GROUP_ROW_SCHEMA
    ]


def test_grouped_semantic_row_schema_matrix_is_locked() -> None:
    source = _result_matrix_source("postgres.table", grouped=True)

    assert _error_codes(checked(source)) == []
    assert list(output_types(source).items()) == [
        (name, (type_name, nullability))
        for name, type_name, nullability in RESULT_GROUPED_ROW_SCHEMA
    ]


def test_ir_aggregate_call_matrix_matches_semantic_results() -> None:
    for grouped, expected_schema in (
        (False, RESULT_NO_GROUP_ROW_SCHEMA),
        (True, RESULT_GROUPED_ROW_SCHEMA),
    ):
        _assert_aggregate_matrix(
            _result_matrix_source("postgres.table", grouped=grouped), expected_schema
        )


def test_postgres_and_private_mysql_sql_matrix_is_stable() -> None:
    cases = (
        (
            "postgres.table",
            "postgres",
            (
                'COUNT(*) AS "total"',
                'COUNT("raw") AS "count_raw"',
                'COUNT("payload") AS "count_payload"',
                'COUNT("customer_id") AS "count_customer"',
                'COUNT(DISTINCT "customer_id") AS "unique_customer"',
                'COUNT(DISTINCT lower(trim("status"))) AS "unique_normalized"',
                'COALESCE(SUM("price"), 0) AS "total_price"',
                'AVG("price") AS "average_price"',
                'MIN("price") AS "smallest_price"',
                'MAX("price") AS "largest_price"',
                'COALESCE(CAST(SUM(CAST((CAST("amount" AS bigint) + "tax") AS pg_catalog.int8)) AS pg_catalog.int8), 0) AS "total_expr"',
                'AVG(("price" - "discount")) AS "decimal_average_expr"',
            ),
        ),
        (
            "mysql.table",
            "mysql",
            (
                "COUNT(*) AS `total`",
                "COUNT(`raw`) AS `count_raw`",
                "COUNT(`payload`) AS `count_payload`",
                "COUNT(`customer_id`) AS `count_customer`",
                "COUNT(DISTINCT `customer_id`) AS `unique_customer`",
                f"COUNT(DISTINCT {mysql_lower('TRIM(`status`)')} COLLATE utf8mb4_0900_bin) AS `unique_normalized`",
                "COALESCE(SUM(`price`), 0) AS `total_price`",
                "AVG(`price`) AS `average_price`",
                "MIN(`price`) AS `smallest_price`",
                "MAX(`price`) AS `largest_price`",
                "COALESCE(SUM((`amount` + `tax`)), 0) AS `total_expr`",
                "AVG((`price` - `discount`)) AS `decimal_average_expr`",
            ),
        ),
    )

    for connector, dialect, expected_fragments in cases:
        (text,) = sql(_result_matrix_source(connector, grouped=False), dialect).values()
        for fragment in expected_fragments:
            assert fragment in text


def test_count_field_boundary_types_are_locked_with_enum_fail_closed() -> None:
    accepted_cases = (
        ("Bytes", "raw", 'COUNT("raw")', "COUNT(`raw`)"),
        ("Json", "payload", 'COUNT("payload")', "COUNT(`payload`)"),
        ("UUID", "id", 'COUNT("id")', "COUNT(`id`)"),
    )
    for field_type, field_name, postgres_fragment, mysql_fragment in accepted_cases:
        source = _count_field_source(field_type, field_name, "postgres.table")
        mysql_source = _count_field_source(field_type, field_name, "mysql.table")

        (postgres_sql,) = sql(source).values()
        (mysql_sql,) = sql(mysql_source, "mysql").values()
        assert postgres_fragment in postgres_sql
        assert mysql_fragment in mysql_sql

    any_result = checked(_count_field_source("Any", "anything", "postgres.table"))
    assert _error_codes(any_result) == ["PIE-S2314"]

    for connector in ("postgres.table", "mysql.table"):
        assert _error_codes(checked(_enum_count_source(connector))) == ["PIE-S2314"]


@pytest.mark.parametrize(
    "projection",
    [
        "value = count(1)",
        "value = count_distinct(len(status))",
        "value = count_distinct(amount + tax)",
        "value = min(amount % tax)",
        "value = max(abs(score))",
        "value = sum(1)",
        "value = avg(1)",
        "value = sum(avg(amount))",
        "value = sum(amount) if any(o.amount > 0 for o in orders) else 1",
        "value = sum(amount / tax)",
    ],
)
def test_unsupported_aggregate_expansion_boundaries_fail_closed(
    projection: str,
) -> None:
    source = (
        RESULT_MATRIX_SHAPE
        + 'source orders: Order = postgres.table("orders")\n'
        + "table aggregate_stats:\n"
        + "    from orders\n"
        + "    select:\n"
        + f"        {projection}\n"
    )

    assert _error_codes(checked(source)) != []
    assert run("emit-sql", source, "--dialect", "postgres")[1]["artifacts"] == []


def _result_matrix_source(connector: str, *, grouped: bool) -> str:
    relation = (
        "table aggregate_stats_by_status:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        f"{RESULT_GROUPED_PROJECTIONS}"
        if grouped
        else "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"{RESULT_NO_GROUP_PROJECTIONS}"
    )
    return (
        RESULT_MATRIX_SHAPE
        + f'source orders: Order = {connector}("orders")\n'
        + relation
    )


def _count_field_source(field_type: str, field_name: str, connector: str) -> str:
    return (
        "shape BoundaryOrder:\n"
        f"    {field_name}: {field_type}\n"
        f'source orders: BoundaryOrder = {connector}("orders")\n'
        "table counts:\n"
        "    from orders\n"
        "    select:\n"
        f"        value = count({field_name})\n"
    )


def _enum_count_source(connector: str) -> str:
    return (
        "enum Status:\n"
        "    active\n"
        "    paused\n"
        "shape EnumOrder:\n"
        "    status: Status\n"
        f'source orders: EnumOrder = {connector}("orders")\n'
        "table status_counts:\n"
        "    from orders\n"
        "    select:\n"
        "        value = count(status)\n"
    )


def _matrix_source(connector: str, *, grouped: bool) -> str:
    relation = (
        "table aggregate_stats_by_status:\n"
        "    from orders\n"
        "    group by:\n"
        "        status\n"
        "    select:\n"
        f"{GROUPED_PROJECTIONS}"
        if grouped
        else "table aggregate_stats:\n"
        "    from orders\n"
        "    select:\n"
        f"{NO_GROUP_PROJECTIONS}"
    )
    return MATRIX_SHAPE + f'source orders: Order = {connector}("orders")\n' + relation


def _type_of(item: dict) -> tuple[str, str]:
    return item["canonical_name"], item["nullability"]


def _assert_aggregate_matrix(
    source: str,
    expected_schema: tuple[tuple[str, str, str], ...],
) -> None:
    """``explain``'s outputs, projections and aggregate calls of the last relation."""

    found = relation(source)
    assert [
        (field["name"], _type_of(field["type"])[0], field["nullability"])
        for field in found["output_schema"]["fields"]
    ] == list(expected_schema)
    projections = {item["name"]: item for item in found["projections"]}
    aggregates = {item["projection_name"]: item for item in found["aggregates"]}

    for name, expected_type, expected_nullability in expected_schema:
        projection = projections[name]
        if name == "status":
            assert projection["expression_kind"] == "field_ref"
            assert name not in aggregates
            continue
        assert projection["expression_kind"] == "aggregate_call", name
        assert _type_of(projection["type"]) == (expected_type, expected_nullability)
        aggregate = aggregates[name]
        assert _type_of(aggregate["result_type"]) == (
            expected_type,
            expected_nullability,
        )
        function, argument_count, field_names = AGGREGATES[name]
        assert aggregate["function"] == function
        assert len(aggregate["arguments"]) == argument_count
        assert (
            tuple(
                leaf["field"]
                for argument in aggregate["arguments"]
                for leaf in argument["field_leaves"]
            )
            == field_names
        )


def _error_codes(result: Checked) -> list[str]:
    return [
        diagnostic.code
        for diagnostic in result.diagnostics
        if diagnostic.severity == "error"
    ]


@pytest.mark.parametrize(
    "expression,code",
    [
        ("sum(amount) + tax", "PIE-S2318"),
        ("sum(amount) if tax > 0 else 0", "PIE-S2318"),
        ("tax > sum(amount)", "PIE-S2318"),
        ("sum(amount) + avg(sum(tax))", "PIE-S2311"),
        ("round(avg(score), 2)", "PIE-S2104"),
        ('sum(amount) if True else "a"', "PIE-S2105"),
        ("sum(amount) if count() else 0", "PIE-S2105"),
        ("1 if any(o.amount > 0 for o in orders) else count()", "PIE-S2310"),
        ("lower(min(amount))", "PIE-S2104"),
    ],
)
def test_scalar_aggregate_results_keep_their_remaining_boundaries(expression, code):
    source = MATRIX_SHAPE + 'source orders: Order = postgres.table("orders")\n'
    source += f"query q:\n    from orders\n    select value = {expression}\n"
    assert code in _error_codes(checked(source))


def test_aggregate_composition_rejects_a_sibling_computed_let_with_the_same_value():
    source = MATRIX_SHAPE + 'source orders: Order = postgres.table("orders")\n'
    source += "query q:\n    from orders\n    let bucket = amount + tax\n    let other = amount + tax\n    group by bucket\n    select value = other + sum(amount)\n"
    assert _error_codes(checked(source)) == ["PIE-S2318"]


_ORDERS = MATRIX_SHAPE + 'source orders: Order = postgres.table("orders")\n'


@pytest.mark.parametrize(
    "expression",
    [
        'region if region is not None else "(none)"',
        '"north" if region == "n" else "south" if region == "s" else None',
        "region is None",
        'region in ("n", "s") and not (region == "x")',
        'region like "n%"',
        "1 if 1 < 2 else 2",
        "None",
        "None if region is None else None",
    ],
)
def test_a_grouped_output_computes_over_keys_beside_an_aggregate(expression):
    """Without an aggregate the query stays the pure grouping that it is."""
    query = f"query q:\n    from orders\n    group by region\n    select:\n        value = {expression}\n"
    assert _error_codes(checked(_ORDERS + query + "        n = count()\n")) == []
    assert _error_codes(checked(_ORDERS + query)) == ["PIE-S2320"]


@pytest.mark.parametrize(
    "expression", ["1", '"all"', "None", "1 + 2", 'lower("A")', "1 if 1 < 2 else 2"]
)
def test_a_constant_stands_beside_an_aggregate_of_all_rows(expression):
    query = f"query q:\n    from orders\n    select value = {expression}, n = count()\n"
    assert _error_codes(checked(_ORDERS + query)) == []


@pytest.mark.parametrize("expression", ["amount", "amount + 1", "amount is None"])
def test_a_row_value_does_not_stand_beside_an_aggregate_of_all_rows(expression):
    query = f"query q:\n    from orders\n    select value = {expression}, n = count()\n"
    assert _error_codes(checked(_ORDERS + query)) == ["PIE-S2312"]


def test_a_grouped_output_names_each_field_that_is_no_key():
    query = "query q:\n    from orders\n    group by region\n    select:\n"
    query += "        value = amount if tax > 0 else 0\n        n = count()\n"
    result = checked(_ORDERS + query)
    assert [(d.code, d.message.split(";")[0]) for d in result.diagnostics] == [
        ("PIE-S2318", "Grouped projection is not a GROUP BY key: amount"),
        ("PIE-S2318", "Grouped projection is not a GROUP BY key: tax"),
    ]


def test_composed_ordered_aggregate_keeps_its_unique_order_requirement():
    source = MATRIX_SHAPE + 'source orders: Order = postgres.table("orders")\n'
    source += "query q:\n    from orders\n    select value = coalesce(first(amount, order by tax), 0)\n"
    result = checked(source)
    assert _error_codes(result) == ["PIE-S2104"]
    assert "unique key" in result.diagnostics[0].message


@pytest.mark.parametrize(
    "projection,code",
    [
        ("label = amount + 1, n = count()", "PIE-S2318"),
        ("label = label + 1, n = count()", "PIE-S2102"),
        ("label = later + 1, later = count()", "PIE-S2102"),
        ("label = 7", "PIE-S2320"),
        ("region", "PIE-S2320"),
    ],
)
def test_grouped_zero_leaf_outputs_keep_raw_self_forward_and_no_aggregate_refusals(
    projection: str, code: str
) -> None:
    result = checked(
        "shape Order:\n    region: Text\n    amount: Int\n"
        'source orders: Order = postgres.table("orders")\n'
        + f"query q:\n    from orders\n    group by region\n    select {projection}\n"
    )
    assert any(d.code == code for d in result.diagnostics)
